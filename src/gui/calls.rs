//! Voice calls, watching streams and our own Go Live: joining, leaving and the events of their connections.

use super::*;

impl Gui {
    /// A key in the window: the new push-to-talk key while it is being
    /// chosen, otherwise push-to-talk itself (when the system-wide key is
    /// not registered: that one already reports it).
    pub(super) fn window_key(
        &mut self,
        code: &str,
        modifiers: crate::audio::hotkey::Modifiers,
        down: bool,
    ) -> Task<Message> {
        use crate::audio::hotkey::Hotkey;
        if let Some(p) = self.settings_panel.as_mut().filter(|p| p.choosing_key) {
            if !down {
                return Task::none();
            }
            if code == "Escape" {
                p.choosing_key = false;
                return Task::none();
            }
            // A modifier alone, or a key that cannot be used: keep waiting.
            let Some(key) = Hotkey::from_press(code, modifiers) else {
                return Task::none();
            };
            p.choosing_key = false;
            return self.update(Message::Setting(settings::Change::PushToTalkKey(Some(
                key.to_string(),
            ))));
        }
        let Some(key) = self.push_to_talk_key() else {
            return Task::none();
        };
        if self.ptt.key().is_some() || code != key.code {
            return Task::none();
        }
        let held = down && modifiers == key.modifiers;
        if held != self.ptt_window_held {
            self.ptt_window_held = held;
            if let Some(h) = self.voice.as_ref().and_then(|v| v.handle.as_ref()) {
                h.push_to_talk(held);
            }
        }
        Task::none()
    }

    /// Push-to-talk is in use: in a call, turned on, with a key.
    pub(super) fn push_to_talk_key(&self) -> Option<crate::audio::hotkey::Hotkey> {
        if !self.settings.audio.push_to_talk || !self.voice.as_ref().is_some_and(voice::VoiceUi::is_live) {
            return None;
        }
        self.settings
            .audio
            .push_to_talk_key
            .as_deref()
            .and_then(crate::audio::hotkey::Hotkey::parse)
    }

    /// The system-wide push-to-talk key registered exactly while it is in
    /// use (Windows keeps that key for Rico while it is registered).
    pub(super) fn sync_push_to_talk(&mut self) {
        let key = self.push_to_talk_key();
        if key.as_ref().map(ToString::to_string).as_deref() == self.ptt.key() {
            return;
        }
        if key.is_none() {
            self.ptt_window_held = false;
        }
        if let Err(e) = self.ptt.set(key.as_ref()) {
            self.status = Some((e, true));
        }
    }

    pub(super) fn join_voice(&mut self, channel_id: String) {
        if !self.store.can_connect(&channel_id) {
            self.status = Some((
                t(
                    "You do not have permission to join this voice channel.",
                    "Non hai il permesso di entrare in questo canale vocale.",
                )
                .into(),
                true,
            ));
            return;
        }
        if self
            .voice
            .as_ref()
            .is_some_and(|v| v.channel_id == channel_id && v.is_live())
        {
            return;
        }
        // No server: a call, only in a conversation we have.
        let guild_id = self.store.channel_guild.get(&channel_id).cloned();
        if guild_id.is_none() && !self.store.is_dm(&channel_id) {
            return;
        }
        // Our stream belongs to the channel we leave.
        self.stop_golive(None);
        if self.demo || self.gateway_link.is_none() {
            self.leave_voice();
        } else {
            // Switching channel: the new voice state moves us. Sending "leave"
            // first would make its late update close the new connection.
            self.stop_voice_connection();
        }
        self.voice_attempt += 1;
        if !self.demo {
            let Some(link) = &self.gateway_link else {
                self.status = Some((
                    t(
                        "Not connected to Discord: try again shortly.",
                        "Non connesso a Discord: riprova tra poco.",
                    )
                    .into(),
                    true,
                ));
                return;
            };
            link.voice_state(guild_id.clone(), Some(channel_id.clone()));
        }
        tracing::info!("voice: joining a voice channel");
        let mut v = voice::VoiceUi::new(guild_id, channel_id, self.demo, self.voice_attempt);
        // Already in that channel for Discord: our state will not be sent again.
        let me = self.store.me_id().map(str::to_string);
        let already_there = me.and_then(|me| self.store.voice.get(&me).cloned())
            == Some((v.guild_id.clone(), v.channel_id.clone()));
        if !self.demo && already_there {
            v.session_id.clone_from(&self.voice_session);
            v.confirmed = v.session_id.is_some();
        }
        self.voice = Some(v);
    }

    /// Opens a profile card; the data is downloaded only now (or reused
    /// from earlier in this session).
    /// Asks Discord where the preview of the open stream card is.
    /// The small preview of a stream under the mouse: asked if never asked
    /// or older than a minute.
    pub(super) fn hover_stream(&mut self, s: stream::StreamRef) -> Task<Message> {
        let Some(key) = self.store.stream_key(&s.user_id) else {
            return Task::none();
        };
        if media::stream_key(s.guild_id.as_deref(), &s.channel_id, &s.user_id).as_ref() != Some(&key)
            || !stream::HoverPreview::stale(self.hover_previews.get(&key))
        {
            return Task::none();
        }
        // Only streams still on, and a bounded number of them.
        let store = &self.store;
        self.hover_previews.retain(|k, _| {
            k.rsplit(':')
                .next()
                .and_then(|user| store.stream_key(user))
                .as_ref()
                == Some(k)
        });
        if self.hover_previews.len() >= stream::MAX_HOVER_PREVIEWS {
            return Task::none();
        }
        let mut preview = stream::HoverPreview {
            state: stream::PreviewState::Loading,
            asked: std::time::Instant::now(),
        };
        if self.demo {
            let url = format!("demo://stream/{}", s.user_id);
            let (w, h) = stream::PREVIEW_PX;
            self.remember_small_image(url.clone(), demo_shaped(w, h, media::Shape::Plain));
            preview.state = stream::PreviewState::Ready(url);
            self.hover_previews.insert(key, preview);
            return Task::none();
        }
        self.hover_previews.insert(key, preview);
        self.stream_preview_task(s)
    }

    pub(super) fn fetch_stream_preview(&mut self) -> Task<Message> {
        let Some(v) = &self.stream_view else {
            return Task::none();
        };
        let s = v.stream.clone();
        if self.demo {
            // The demo preview is drawn locally.
            let url = format!("demo://stream/{}", s.user_id);
            if let Some(v) = &mut self.stream_view {
                v.state = stream::PreviewState::Ready(url.clone());
            }
            let (w, h) = stream::PREVIEW_PX;
            self.remember_small_image(url, demo_shaped(w, h, media::Shape::Plain));
            return Task::none();
        }
        self.stream_preview_task(s)
    }

    /// Asks Discord for the preview of a stream; the answer is
    /// [`Message::StreamPreviewLoaded`].
    pub(super) fn stream_preview_task(&self, s: stream::StreamRef) -> Task<Message> {
        let Some(rest) = self.rest.clone() else {
            return Task::none();
        };
        Task::perform(
            async move {
                let result = rest
                    .stream_preview(s.guild_id.as_deref(), &s.channel_id, &s.user_id)
                    .await
                    .map_err(|e| format!("{e:#}"));
                (s, result)
            },
            |(stream, result)| Message::StreamPreviewLoaded { stream, result },
        )
    }

    /// Asks the previews of the streams the call view shows that are not
    /// watched (those show live): only missing or old ones, at most
    /// [`watch::MAX_OTHER_STREAMS`].
    pub(super) fn other_stream_previews(&mut self) -> Task<Message> {
        if !self.call_shown() {
            return Task::none();
        }
        let streams = match (self.watching.current(), &self.voice) {
            (Some(w), _) => {
                call::channel_streams(&self.store, w.stream.guild_id.as_deref(), &w.stream.channel_id)
            }
            (None, Some(v)) => call::channel_streams(&self.store, v.guild_id.as_deref(), &v.channel_id),
            (None, None) => Vec::new(),
        };
        let wanted: Vec<_> = streams
            .into_iter()
            .filter(|s| !self.watching.watches(&s.user_id))
            .take(watch::MAX_OTHER_STREAMS)
            .collect();
        let tasks: Vec<_> = wanted.into_iter().map(|s| self.hover_stream(s)).collect();
        Task::batch(tasks)
    }

    /// Our webcam on or off. Only this click opens the camera; leaving the
    /// call (or switching channel) drops it, which releases the camera.
    fn toggle_camera(&mut self) {
        if self.voice.as_ref().is_some_and(|v| v.camera.is_some()) {
            self.stop_camera();
            return;
        }
        let Some(v) = self.voice.as_mut() else { return };
        // Video in a voice channel needs the same permission as Go Live.
        if !self.store.can(&v.channel_id, permissions::STREAM)
            || !matches!(v.status, voice::Status::Connected(_))
        {
            return;
        }
        let Some(handle) = v.handle.clone() else { return };
        let me = self.store.me_id().map(str::to_string);
        let preview = me.as_deref().and_then(|me| v.cameras.sink_for(me));
        match crate::capture::start_camera(v.demo, preview) {
            Ok(running) => {
                handle.set_camera(Some(voice_net::CameraFeed {
                    outbox: running.outbox(),
                    quality: crate::capture::CAMERA_QUALITY,
                }));
                v.camera = Some(running);
                v.audio_error = None;
                tracing::info!("camera: on");
                self.announce_camera(true);
            }
            Err(e) => v.audio_error = Some(tf!("Webcam: {e:#}", "Webcam: {e:#}")),
        }
    }

    /// Turns our webcam off: no more frames, the camera released, and
    /// Discord told.
    pub(super) fn stop_camera(&mut self) {
        let Some(v) = self.voice.as_mut() else { return };
        let Some(running) = v.camera.take() else { return };
        drop(running);
        if let Some(h) = &v.handle {
            h.set_camera(None);
        }
        if let Some(me) = self.store.me_id() {
            v.cameras.forget(me);
        }
        tracing::info!("camera: off");
        self.announce_camera(false);
    }

    /// Our voice state with the webcam on or off (in the demo, only here).
    fn announce_camera(&mut self, on: bool) {
        let Some(v) = self.voice.as_ref() else { return };
        if v.demo {
            if let Some(me) = self.store.me_id().map(str::to_string) {
                if let Some(flags) = self.store.voice_status.get_mut(&me) {
                    flags.video = on;
                }
            }
        } else if let Some(link) = &self.gateway_link {
            link.voice_state_with_video(v.guild_id.clone(), Some(v.channel_id.clone()), on);
        }
    }

    /// The call view is on screen: a watched stream (not in the mini
    /// player), or our voice channel's call.
    pub(super) fn call_shown(&self) -> bool {
        self.screen == Screen::Main
            && if self.watching.is_empty() {
                self.call_open && self.voice.is_some()
            } else {
                !self.watching.minimized()
            }
    }

    pub(super) fn view_call(&self) -> Element<'_, Message> {
        let voice = self.voice.as_ref();
        let can = |perm| voice.is_some_and(|v| self.store.can(&v.channel_id, perm));
        // Big: the stream in focus, or the only one; two or more without a
        // focus play side by side (`call::view`).
        let stage = self.watching.big().map(|w| {
            watch::stage(
                w,
                &self.watching,
                &self.store,
                voice,
                &self.small_images,
                &self.hover_previews,
                watch::WindowLayout {
                    fullscreen: self.fullscreen,
                    members: self.watch_members,
                    can_speak: can(permissions::SPEAK),
                    can_video: can(permissions::STREAM),
                    watched: self.watching.len(),
                },
            )
        });
        match voice {
            Some(v) => call::view(
                call::Context {
                    store: &self.store,
                    voice: v,
                    images: &self.small_images,
                    hover: &self.hover_previews,
                    audio: &self.settings.audio,
                    watching: &self.watching,
                    me: self.store.me_id(),
                    can_speak: can(permissions::SPEAK),
                    can_stream: can(permissions::STREAM),
                    live: self.golive.is_some(),
                },
                stage,
                self.watch_members,
            ),
            // Still joining the stream's channel: the stream alone.
            None => opaque(
                container(stage.unwrap_or_else(|| Space::new().into()))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .style(fill(iced::Color::BLACK)),
            ),
        }
    }

    /// Tells the voice connection whether the webcams are on screen (out of
    /// sight they are not decoded), and keeps a picture
    /// slot only for whoever has the webcam on in our channel.
    pub(super) fn sync_video_shown(&mut self) {
        let shown = self.call_shown();
        let Some(v) = self.voice.as_mut() else { return };
        if shown {
            let store = &self.store;
            let channel = &v.channel_id;
            let me = store.me_id();
            let ours = v.camera.is_some();
            let with_camera = |u: &str| {
                (ours && me == Some(u))
                    || (store.voice.get(u).is_some_and(|(_, c)| c == channel)
                        && store.voice_status.get(u).is_some_and(|f| f.video))
            };
            v.cameras.keep_only(with_camera);
            if v.demo {
                let users: Vec<String> = store
                    .voice_members(channel)
                    .into_iter()
                    .map(|(u, _)| u)
                    .filter(|u| with_camera(u))
                    .collect();
                v.cameras.demo(&users);
            }
        }
        if v.video_shown == shown {
            return;
        }
        let Some(h) = &v.handle else { return };
        h.show_video(shown);
        v.video_shown = shown;
        if !shown {
            // Old pictures would show until the next keyframe.
            v.cameras.keep_only(|_| false);
        }
    }

    /// Closes our voice connection without telling Discord we left.
    pub(super) fn stop_voice_connection(&mut self) {
        if let Some(handle) = self.voice.take().and_then(|v| v.handle) {
            handle.leave();
        }
    }

    /// "Watch" in the stream card. Discord only lets you watch from inside
    /// the voice channel: we join it first if needed (microphone off).
    /// Full screen on or off, for the stream window.
    pub(super) fn set_fullscreen(&mut self, on: bool) -> Task<Message> {
        if self.fullscreen == on {
            return Task::none();
        }
        self.fullscreen = on;
        for w in self.watching.iter_mut() {
            w.controls_shown = false;
        }
        window_mode(if on {
            window::Mode::Fullscreen
        } else {
            window::Mode::Windowed
        })
    }

    pub(super) fn watch_stream(&mut self, s: stream::StreamRef) -> Task<Message> {
        if !self.store.can_connect(&s.channel_id) {
            self.status = Some((
                t(
                    "You do not have permission to join this voice channel.",
                    "Non hai il permesso di entrare in questo canale vocale.",
                )
                .into(),
                true,
            ));
            return Task::none();
        }
        let Some(key) = self.store.stream_key(&s.user_id) else {
            return Task::none();
        };
        // Already watched: put in focus (and back from the mini player).
        if self.watching.watches(&s.user_id) {
            self.watching.set_minimized(false);
            self.watching.set_focus(Some(&s.user_id));
            return Task::none();
        }
        // Into the channel first: switching channel stops the streams of
        // the other one (leaving it stops them all).
        if self.voice.as_ref().is_none_or(|v| v.channel_id != s.channel_id) {
            self.stop_watching();
            self.join_voice(s.channel_id.clone());
        }
        if self.watching.len() >= watch::MAX_WATCHED {
            self.status = Some((
                tf!(
                    "You can watch up to {} streams at once: stop one first.",
                    "Puoi guardare fino a {} dirette insieme: chiudine prima una.",
                    watch::MAX_WATCHED
                ),
                true,
            ));
            return Task::none();
        }
        // Stopping later goes back to the call, not to the chat.
        self.call_open = true;
        let mut w = watch::WatchUi::new(s, key, self.demo, self.stream_volume);
        if self.demo {
            // No Discord in the demo: a moving test picture.
            w.status = watch::Status::Watching;
            watch::demo_feed(&w.frames);
        }
        // Side by side with the others: a new one shows them all together.
        self.watching.add(w);
        self.watching.set_focus(None);
        self.ask_to_watch();
        // The avatars of the people next to the stream.
        self.request_previews()
    }

    /// Op 20 for each stream not asked yet, as soon as we are connected to
    /// its voice channel.
    pub(super) fn ask_to_watch(&mut self) {
        let Some(link) = self.gateway_link.as_ref() else {
            return;
        };
        let voice = self.voice.as_ref();
        for w in self.watching.iter_mut().filter(|w| !w.asked && !w.demo) {
            let connected = voice.is_some_and(|v| {
                v.channel_id == w.stream.channel_id && matches!(v.status, voice::Status::Connected(_))
            });
            if connected {
                link.watch_stream(w.key.clone());
                w.asked = true;
                w.status = watch::Status::Asking;
            }
        }
    }

    /// Stops watching every stream; we stay in the voice channel.
    pub(super) fn stop_watching(&mut self) {
        for w in self.watching.take_all() {
            self.close_watch(w);
        }
    }

    /// Stops watching one stream, from the side-by-side view or the window.
    fn stop_watching_of(&mut self, user_id: &str) -> Task<Message> {
        if let Some(w) = self.watching.remove(user_id) {
            self.close_watch(w);
        }
        self.other_stream_previews()
    }

    /// The controls over the stream that the controls act on, shown again
    /// as if the mouse had moved.
    fn show_stream_controls(&mut self) {
        if let Some(w) = self.watching.current_mut() {
            w.mouse_moved(std::time::Instant::now());
        }
    }

    /// Stops watching one stream (op 19) and closes its connection.
    fn close_watch(&self, w: watch::WatchUi) {
        if let Some(h) = &w.handle {
            h.leave();
        }
        if let (true, Some(link)) = (w.asked, &self.gateway_link) {
            link.stop_stream(w.key);
        }
    }

    pub(super) fn on_watch_voice(&mut self, streamer: &str, ev: VoiceEvent) {
        let Some(w) = self.watching.of_mut(streamer) else {
            return;
        };
        match ev {
            VoiceEvent::Handle(h) => {
                if self.voice.as_ref().is_some_and(|v| v.deafened) {
                    h.set_deafened(true);
                }
                w.handle = Some(h);
                w.apply_volume();
            }
            VoiceEvent::Connected { .. } => w.status = watch::Status::Watching,
            VoiceEvent::Reconnecting(_) => w.status = watch::Status::Connecting,
            VoiceEvent::Stats(s) => w.stats = s,
            VoiceEvent::Closed(reason) => {
                // Already ended by Discord: that reason stays.
                if w.ended_at.is_none() {
                    let reason = reason.unwrap_or_else(|| {
                        t(
                            "The stream connection closed.",
                            "La connessione alla diretta si è chiusa.",
                        )
                        .into()
                    });
                    w.end(reason, std::time::Instant::now());
                }
            }
            VoiceEvent::AudioError(e) => self.status = Some((e, true)),
            _ => {}
        }
    }

    /// "Stream" in the call panel: the window to choose what, with the
    /// list made off the interface thread.
    pub(super) fn open_golive(&mut self) -> Task<Message> {
        let Some(v) = self
            .voice
            .as_ref()
            .filter(|v| matches!(v.status, voice::Status::Connected(_)))
        else {
            return Task::none();
        };
        if !self.store.can(&v.channel_id, permissions::STREAM) {
            self.status = Some((
                t(
                    "You do not have permission to stream in this channel.",
                    "Non hai il permesso di trasmettere in questo canale.",
                )
                .into(),
                true,
            ));
            return Task::none();
        }
        self.golive_picker = Some(golive::Picker::default());
        let demo = self.demo;
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || golive::sources(demo))
                    .await
                    .unwrap_or_default()
            },
            Message::GoLiveSources,
        )
    }

    /// "Go Live" in the picker: the capture starts, then the stream.
    pub(super) fn start_golive(&mut self) {
        let Some(p) = self.golive_picker.as_mut() else {
            return;
        };
        let Some(source) = p.source().cloned() else { return };
        let Some(v) = self
            .voice
            .as_ref()
            .filter(|v| matches!(v.status, voice::Status::Connected(_)))
        else {
            p.error = Some(t("Join a voice channel first.", "Prima entra in un canale vocale.").into());
            return;
        };
        let (guild_id, channel_id) = (v.guild_id.clone(), v.channel_id.clone());
        let Some(me) = self.store.me_id().map(str::to_string) else {
            return;
        };
        let Some(key) = media::stream_key(guild_id.as_deref(), &channel_id, &me) else {
            return;
        };
        if !self.demo && self.gateway_link.is_none() {
            p.error = Some(
                t(
                    "Not connected to Discord: try again shortly.",
                    "Non connesso a Discord: riprova tra poco.",
                )
                .into(),
            );
            return;
        }
        let preview = std::sync::Arc::new(watch::FrameSlot::default());
        let quality = self.settings.golive_quality;
        let options = crate::capture::Options {
            quality,
            sound: self.settings.golive_sound,
            preview: Some(preview.sink()),
        };
        let running = match crate::capture::start(&source, options) {
            Ok(r) => r,
            Err(e) => {
                p.error = Some(tf!("Could not start: {e:#}", "Impossibile avviare: {e:#}"));
                return;
            }
        };
        self.golive_picker = None;
        self.golive_attempt += 1;
        let sound_error = running.sound_error.clone();
        self.golive = Some(golive::GoLiveUi {
            guild_id: guild_id.clone(),
            channel_id: channel_id.clone(),
            key,
            status: if self.demo {
                golive::Status::Connecting
            } else {
                golive::Status::Starting
            },
            source_name: source.name.clone(),
            quality,
            rtc_server_id: None,
            server: None,
            attempt: self.golive_attempt,
            handle: None,
            stats: voice_net::VoiceStats::default(),
            encryption: voice_net::Encryption::Pending,
            preview,
            demo: self.demo,
            sound_error,
            running,
        });
        if self.demo {
            // Our LIVE badge next to us in the channel, as Discord would show it.
            self.store.streaming.insert(me);
        } else if let Some(link) = &self.gateway_link {
            link.start_stream(guild_id, channel_id);
        }
        tracing::info!("golive: started ({:?}, {})", source.kind, quality.label());
    }

    /// Ends our stream (button, leaving the call, Discord, the window
    /// closed): op 19, connection closed, capture stopped. `reason` is shown.
    pub(super) fn stop_golive(&mut self, reason: Option<String>) {
        let Some(g) = self.golive.take() else { return };
        if let Some(h) = &g.handle {
            h.leave();
        }
        if g.demo {
            if let Some(me) = self.store.me_id().map(str::to_string) {
                self.store.streaming.remove(&me);
            }
        } else if let Some(link) = &self.gateway_link {
            link.stop_stream(g.key.clone());
        }
        tracing::info!("golive: stopped: {}", g.stats.video_out());
        // Dropping `g` stops the capture and releases the screen and the sound.
        drop(g);
        if let Some(r) = reason {
            self.status = Some((r, true));
        }
    }

    pub(super) fn on_golive_voice(&mut self, ev: VoiceEvent) {
        let Some(g) = self.golive.as_mut() else { return };
        match ev {
            VoiceEvent::Handle(h) => {
                // Our stream's connection plays nothing.
                h.set_deafened(true);
                g.handle = Some(h);
            }
            VoiceEvent::Connected { .. } => g.status = golive::Status::Connected,
            VoiceEvent::Reconnecting(_) => g.status = golive::Status::Connecting,
            VoiceEvent::Encryption(e) => g.encryption = e,
            VoiceEvent::Stats(s) => {
                g.stats = s;
                if g.running.has_ended() {
                    self.stop_golive(Some(
                        t(
                            "The streamed window was closed: stream ended.",
                            "La finestra trasmessa è stata chiusa: diretta finita.",
                        )
                        .into(),
                    ));
                }
            }
            VoiceEvent::Closed(reason) => {
                let reason = reason.map(|r| tf!("Stream ended: {r}", "Diretta finita: {r}"));
                self.stop_golive(
                    reason.or_else(|| Some(t("Your stream has ended.", "La tua diretta è finita.").into())),
                );
            }
            VoiceEvent::AudioError(e) => self.status = Some((e, true)),
            _ => {}
        }
    }

    pub(super) fn leave_voice(&mut self) {
        self.calling = None;
        self.call_open = false;
        self.stop_golive(None);
        self.stop_watching();
        let Some(v) = self.voice.take() else { return };
        if let Some(handle) = &v.handle {
            handle.leave();
        }
        if v.demo {
            if let Some(me) = self.store.me_id().map(str::to_string) {
                self.store.voice.remove(&me);
            }
            self.store.end_call(&v.channel_id);
        } else if let Some(link) = &self.gateway_link {
            link.voice_state(v.guild_id, None);
        }
    }

    /// Our voice state carries the `session_id` for the voice server; if
    /// Discord removes us from the channel, it closes here too.
    pub(super) fn on_voice_state(&mut self, state: VoiceState) {
        self.store.apply_voice_state(&state, None);
        if self.store.me_id() != Some(state.user_id.as_str()) {
            return;
        }
        self.voice_session = state.channel_id.is_some().then(|| state.session_id.clone());
        let Some(v) = self.voice.as_mut().filter(|v| !v.demo) else {
            return;
        };
        let moved = state.channel_id.as_ref().is_some_and(|c| *c != v.channel_id)
            || (state.channel_id.is_none() && v.confirmed && v.guild_id == state.guild_id);
        match state.channel_id {
            Some(channel) => {
                if channel != v.channel_id {
                    // Moved by someone else: start again in the new channel.
                    v.guild_id = state.guild_id;
                    v.channel_id = channel;
                    v.server = None;
                    self.voice_attempt += 1;
                    v.attempt = self.voice_attempt;
                }
                v.session_id = Some(state.session_id);
                v.confirmed = true;
            }
            // A "left" that arrives before Discord confirmed this join belongs
            // to the previous channel: ignored.
            // Nor does one of the other place, between a server's channel and
            // a private call.
            None if v.confirmed && v.guild_id == state.guild_id => self.voice = None,
            None => {}
        }
        if moved {
            self.stop_golive(Some(
                t(
                    "You left the voice channel: stream ended.",
                    "Sei uscito dal canale vocale: diretta finita.",
                )
                .into(),
            ));
        }
    }

    pub(super) fn on_voice(&mut self, ev: VoiceEvent) {
        let me = self.store.me_id().map(str::to_string);
        let Some(v) = self.voice.as_mut() else { return };
        match ev {
            VoiceEvent::VerificationCode { user_id, code } => {
                if let Some(card) = self.verification.as_mut().filter(|c| c.user_id == user_id) {
                    card.code = Some(code);
                }
            }
            VoiceEvent::Handle(h) => v.handle = Some(h),
            VoiceEvent::Connecting => {
                if v.status != voice::Status::Joining {
                    v.status = voice::Status::Connecting;
                }
            }
            VoiceEvent::Connected { mode } => {
                v.status = voice::Status::Connected(mode);
                if v.demo {
                    if let Some(me) = me {
                        self.store
                            .voice
                            .insert(me, (v.guild_id.clone(), v.channel_id.clone()));
                    }
                }
                // A stream was waiting for us to be in its channel.
                self.ask_to_watch();
            }
            VoiceEvent::Speaking { user_id, speaking } => {
                if speaking {
                    v.speaking.insert(user_id);
                } else {
                    v.speaking.remove(&user_id);
                }
            }
            VoiceEvent::Stats(stats) => {
                v.stats = stats;
                // The camera stopped on its own (unplugged, taken, refused).
                if v.camera.as_ref().is_some_and(crate::capture::Running::has_ended) {
                    let error = v.camera.as_ref().and_then(crate::capture::Running::error);
                    self.stop_camera();
                    if let (Some(v), Some(e)) = (self.voice.as_mut(), error) {
                        v.audio_error = Some(e);
                    }
                }
            }
            VoiceEvent::Encryption(e) => v.encryption = e,
            VoiceEvent::Microphone(on) => {
                v.mic_on = on;
                if on {
                    v.deafened = false;
                }
            }
            VoiceEvent::AudioError(e) => v.audio_error = Some(e),
            VoiceEvent::NoiseTooSlow => {
                v.audio_error = Some(
                    t(
                        "DPDFNet was too slow: RNNoise for the rest of the call.",
                        "DPDFNet era troppo lento: RNNoise per il resto della chiamata.",
                    )
                    .to_string(),
                );
                self.noise_notice = true;
            }
            VoiceEvent::Reconnecting(_) => v.status = voice::Status::Reconnecting,
            VoiceEvent::Closed(None) => self.voice = None,
            VoiceEvent::Closed(Some(reason)) => {
                v.status = voice::Status::Failed(reason);
                v.speaking.clear();
                v.handle = None;
                v.mic_on = false;
                // On Discord we would still be in the channel: leave.
                if v.demo {
                    if let Some(me) = me {
                        self.store.voice.remove(&me);
                    }
                } else if let Some(link) = &self.gateway_link {
                    link.voice_state(v.guild_id.clone(), None);
                }
            }
        }
    }

    /// The audio settings to the voice connections (call and stream).
    pub(super) fn push_audio(&self) {
        let call = self.voice.as_ref().and_then(|v| v.handle.as_ref());
        for h in call
            .into_iter()
            .chain(self.watching.iter().filter_map(|w| w.handle.as_ref()))
        {
            h.set_audio(self.settings.audio.clone());
        }
    }
}

impl Gui {
    /// The calls messages of `Gui::handle`.
    pub(super) fn handle_calls(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::JoinVoice(channel_id) => {
                self.join_voice(channel_id);
                return self.handle_calls(Message::OpenCall);
            }
            Message::LeaveVoice => self.leave_voice(),
            Message::OpenCall => {
                self.call_open = self.voice.is_some();
                return self.other_stream_previews();
            }
            Message::CloseCall => self.call_open = false,
            Message::ToggleCamera => self.toggle_camera(),
            Message::ToggleMicrophone => {
                // Only an explicit click turns the microphone on, and only
                // where the channel lets us speak (turning it off is always fine).
                let can_speak = self
                    .voice
                    .as_ref()
                    .is_some_and(|v| self.store.can(&v.channel_id, permissions::SPEAK));
                if let Some(v) = &mut self.voice {
                    if let Some(h) = &v.handle {
                        if v.mic_on || can_speak {
                            h.set_microphone(!v.mic_on);
                        }
                    }
                    v.audio_error = None;
                }
            }
            Message::UserVolume { user_id, percent } => {
                self.settings.audio.set_user_volume(&user_id, percent / 100.0);
                self.push_audio();
            }
            Message::ToggleUserMute(user_id) => {
                let muted = self.settings.audio.muted_users.contains(&user_id);
                self.settings.audio.set_user_muted(&user_id, !muted);
                self.push_audio();
                return self.save_settings();
            }
            Message::OpenStreamPreview(s) => {
                self.profile = None;
                self.stream_view = Some(stream::StreamView::new(s));
                return self.fetch_stream_preview();
            }
            Message::RefreshStreamPreview
                if self
                    .stream_view
                    .as_ref()
                    .is_some_and(stream::StreamView::can_refresh) =>
            {
                if let Some(v) = &mut self.stream_view {
                    v.state = stream::PreviewState::Loading;
                    v.asked = std::time::Instant::now();
                }
                return self.fetch_stream_preview();
            }
            Message::StreamPreviewLoaded { stream, result } => {
                let state = match result {
                    Ok(Some(url)) => stream::PreviewState::Ready(url),
                    Ok(None) => stream::PreviewState::Unavailable,
                    Err(e) => stream::PreviewState::Failed(e),
                };
                if let Some(h) =
                    media::stream_key(stream.guild_id.as_deref(), &stream.channel_id, &stream.user_id)
                        .and_then(|k| self.hover_previews.get_mut(&k))
                {
                    h.state = state.clone();
                }
                if let Some(v) = self.stream_view.as_mut().filter(|v| v.stream == stream) {
                    v.state = state;
                }
                return self.request_small_images();
            }
            Message::HoverStream(s) => return self.hover_stream(s),
            Message::CloseStreamPreview => self.stream_view = None,
            Message::WatchStream => {
                if let Some(s) = self.stream_view.as_ref().map(|v| v.stream.clone()) {
                    self.stream_view = None;
                    let task = self.watch_stream(s);
                    return Task::batch([task, self.other_stream_previews()]);
                }
            }
            Message::WatchStreamOf(s) => {
                let task = self.watch_stream(s);
                self.show_stream_controls();
                return Task::batch([task, self.other_stream_previews()]);
            }
            Message::StopWatching => {
                // The mini player shows one stream but all of them play:
                // its × stops them all.
                if self.watching.minimized() {
                    self.stop_watching();
                    return Task::none();
                }
                let current = self.watching.current().map(|w| w.stream.user_id.clone());
                if let Some(user) = current {
                    return self.stop_watching_of(&user);
                }
            }
            Message::StopWatchingOf(user) => return self.stop_watching_of(&user),
            Message::FocusStream(user) => {
                self.watching.set_focus(user.as_deref());
                self.show_stream_controls();
                return self.other_stream_previews();
            }
            // Esc: out of full screen, else to the mini player (watching
            // goes on in a corner; × there stops it).
            Message::WatchEscape => {
                if self.fullscreen {
                    return self.set_fullscreen(false);
                }
                return self.handle_calls(Message::MinimizeStream);
            }
            Message::MinimizeStream => {
                if !self.watching.is_empty() {
                    self.watching.set_minimized(true);
                    if self.fullscreen {
                        return self.set_fullscreen(false);
                    }
                }
            }
            Message::ExpandStream => {
                self.watching.set_minimized(false);
                self.show_stream_controls();
                return self.other_stream_previews();
            }
            Message::WatchMouseMoved => {
                if let Some(w) = self.watching.current_mut().filter(|w| !w.minimized) {
                    w.mouse_moved(std::time::Instant::now());
                    // Previews of the channel's other streams, when missing
                    // or a minute old (nothing is asked otherwise).
                    return self.other_stream_previews();
                }
            }
            Message::CloseEndedStreams => {
                let ended = self.watching.take_ended(std::time::Instant::now());
                if ended.is_empty() {
                    return Task::none();
                }
                // Also said in the status bar, seen from the chat.
                if let Some((w, watch::Status::Ended(reason))) = ended.last().map(|w| (w, &w.status)) {
                    let name = w.stream.streamer_name(&self.store);
                    self.status = Some((format!("{name}: {reason}"), false));
                }
                for w in ended {
                    self.close_watch(w);
                }
                return self.other_stream_previews();
            }
            Message::WatchIdle => {
                if let Some(w) = self.watching.current_mut() {
                    w.hide_if_idle(std::time::Instant::now());
                }
            }
            Message::ToggleFullscreen if !self.watching.is_empty() => {
                return self.set_fullscreen(!self.fullscreen);
            }
            Message::VideoPressed => {
                let now = std::time::Instant::now();
                if let Some(w) = self.watching.current_mut() {
                    let double = w
                        .last_click
                        .is_some_and(|t| now.duration_since(t) < watch::DOUBLE_CLICK);
                    w.last_click = (!double).then_some(now);
                    w.mouse_moved(now);
                    if double {
                        return self.set_fullscreen(!self.fullscreen);
                    }
                }
            }
            Message::WatchControls(shown) => {
                if let Some(w) = self.watching.current_mut() {
                    w.controls_shown = shown;
                }
            }
            Message::ToggleWatchMembers => self.watch_members = !self.watch_members,
            Message::StreamVolume(percent) => {
                if let Some(w) = self.watching.current_mut() {
                    w.set_volume(percent / 100.0);
                    self.stream_volume = w.volume;
                }
            }
            Message::StreamVolumeStep(steps) => {
                if let Some(w) = self.watching.current_mut() {
                    w.step_volume(steps);
                    self.stream_volume = w.volume;
                }
            }
            Message::ToggleStreamSound(user) => {
                if let Some(w) = self.watching.of_mut(&user) {
                    w.toggle_muted();
                }
            }
            Message::WatchVoice(streamer, ev) => self.on_watch_voice(&streamer, ev),
            Message::OpenGoLive => return self.open_golive(),
            Message::GoLiveSources(list) => {
                if let Some(p) = self.golive_picker.as_mut() {
                    p.set_sources(list);
                }
            }
            Message::GoLiveSelect(i) => {
                if let Some(p) = self.golive_picker.as_mut() {
                    p.selected = Some(i);
                    p.error = None;
                }
            }
            Message::GoLiveQuality(q) => {
                return self.update(Message::Setting(settings::Change::GoLiveQuality(q)));
            }
            Message::GoLiveSound(on) => {
                return self.update(Message::Setting(settings::Change::GoLiveSound(on)));
            }
            Message::CloseGoLive => self.golive_picker = None,
            Message::StartGoLive => self.start_golive(),
            Message::StopGoLive => self.stop_golive(None),
            Message::GoLiveVoice(ev) => self.on_golive_voice(ev),
            Message::PushToTalk(held) if self.push_to_talk_key().is_some() => {
                if let Some(h) = self.voice.as_ref().and_then(|v| v.handle.as_ref()) {
                    h.push_to_talk(held);
                }
            }
            Message::CloseVerification => self.verification = None,
            Message::NoiseNotice(choice) => {
                self.noise_notice = false;
                if let Some(change) = choice {
                    if let Some(v) = &mut self.voice {
                        v.audio_error = None;
                    }
                    return self.update(Message::Setting(change));
                }
            }
            Message::ToggleDeafen => {
                if let Some(v) = &mut self.voice {
                    v.deafened = !v.deafened;
                    if let Some(h) = &v.handle {
                        h.set_deafened(v.deafened);
                    }
                    // The streams' sound follows.
                    for h in self.watching.iter().filter_map(|w| w.handle.as_ref()) {
                        h.set_deafened(v.deafened);
                    }
                }
            }
            Message::Voice(ev) => self.on_voice(ev),
            _ => {}
        }
        Task::none()
    }
}
