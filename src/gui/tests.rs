//! Tests of the GUI, mostly in the demo (no network, no account).

use super::chat::mention_link;
use super::images::decode_size;
use super::*;

fn demo() -> Gui {
    Gui::new(Options {
        demo: true,
        ..Default::default()
    })
    .0
}

#[test]
fn member_list_and_user_card_in_the_demo() {
    let mut gui = demo();
    // Our own server in the demo: its members on the right.
    let _ = gui.update(Message::OpenChannel("2001".into()));
    let list = gui.store.member_lists.get("200").expect("member list");
    let ids: Vec<&str> = list
        .known()
        .filter_map(|r| match r {
            crate::discord::member_list::Row::Member { user_id, .. } => Some(user_id.as_str()),
            _ => None,
        })
        .collect();
    assert!(ids.contains(&"901") && ids.contains(&"902") && ids.contains(&"900"));
    let _ = gui.view();
    // Hidden and shown again from the channel header (saved).
    let _ = gui.update(Message::ToggleMemberList);
    assert!(!gui.settings.member_list);
    let _ = gui.view();
    let _ = gui.update(Message::ToggleMemberList);
    assert!(gui.settings.member_list);

    // The user card: volume only for us, kept by ID.
    let open = || Message::OpenProfile {
        user_id: "902".into(),
        guild_id: Some("200".into()),
    };
    let _ = gui.update(open());
    let _ = gui.view();
    let _ = gui.update(Message::UserVolume {
        user_id: "902".into(),
        percent: 150.0,
    });
    assert_eq!(gui.settings.audio.user_gain("902"), 1.5);
    let _ = gui.update(Message::ToggleUserMute("902".into()));
    assert_eq!(gui.settings.audio.user_gain("902"), 0.0);
    let _ = gui.view();
    let _ = gui.update(Message::ToggleUserMute("902".into()));
    assert_eq!(gui.settings.audio.user_gain("902"), 1.5);
    // Mention: into the message being written, the card closes.
    gui.composer = "hi".into();
    let _ = gui.update(Message::MentionUser("902".into()));
    assert!(gui.composer.starts_with("hi @Marco"), "{}", gui.composer);
    assert_eq!(gui.chosen.apply(&gui.composer), "hi <@902> ");
    assert!(gui.profile.is_none());

    // Moderation in our server: kick and ban wait for a confirmation.
    let _ = gui.update(open());
    assert!(gui.store.moderation("200", "902").kick);
    let _ = gui.update(Message::Moderate(ModAction::Kick));
    assert_eq!(gui.profile.as_ref().unwrap().pending, Some(ModAction::Kick));
    let _ = gui.view();
    let _ = gui.update(Message::CancelModeration);
    assert!(gui.profile.as_ref().unwrap().pending.is_none());
    let _ = gui.update(Message::Moderate(ModAction::Timeout(Some(600))));
    let _ = gui.update(Message::ConfirmModeration);
    assert!(gui.profile.as_ref().unwrap().pending.is_none());
    // The demo answers at once, nothing is sent.
    let _ = gui.update(Message::Moderated {
        user_id: "902".into(),
        guild_id: "200".into(),
        action: ModAction::Timeout(Some(600)),
        result: Ok(()),
    });
    assert!(matches!(gui.profile.as_ref().unwrap().outcome, Some(Ok(_))));
    assert!(gui
        .store
        .member("200", "902")
        .and_then(|m| m.communication_disabled_until.as_deref())
        .is_some_and(|u| crate::permissions::timed_out(Some(u))));
    let _ = gui.view();

    // Not where we have no permission, never on ourselves or the owner.
    assert!(!gui.store.moderation("100", "902").any());
    assert!(!gui.store.moderation("200", "900").any());
    assert!(!gui.store.moderation("100", "901").any());
    let _ = gui.update(Message::CloseProfile);
    let _ = gui.update(Message::OpenProfile {
        user_id: "902".into(),
        guild_id: Some("100".into()),
    });
    let _ = gui.update(Message::Moderate(ModAction::Ban));
    assert!(
        gui.profile.as_ref().unwrap().pending.is_none(),
        "not allowed: nothing"
    );
    let _ = gui.view();
}

#[test]
fn reply_in_the_demo() {
    let mut gui = demo();
    let _ = gui.update(Message::StartReply("60008".into()));
    let r = gui.replying.as_ref().expect("replying");
    assert_eq!(r.author, "Giulia");
    assert!(r.ping);
    let _ = gui.view();
    let _ = gui.update(Message::TogglePingReply);
    let _ = gui.update(Message::ComposerChanged("Thanks!".into()));
    let _ = gui.update(Message::Send);
    assert!(gui.replying.is_none());
    let last = gui.store.messages["1001"].last().unwrap();
    assert_eq!(last.content, "Thanks!");
    assert_eq!(
        last.referenced_message.as_ref().map(|r| r.id.as_str()),
        Some("60008")
    );
    // Esc cancels a reply; another channel drops it.
    let _ = gui.update(Message::StartReply("60008".into()));
    let _ = gui.update(Message::ComposerEscape);
    assert!(gui.replying.is_none());
    let _ = gui.update(Message::StartReply("60008".into()));
    let _ = gui.update(Message::OpenChannel("1003".into()));
    assert!(gui.replying.is_none());
}

#[test]
fn no_reply_where_we_cannot_write() {
    let mut gui = demo();
    let _ = gui.update(Message::OpenChannel("1004".into()));
    let id = gui
        .store
        .messages
        .get("1004")
        .and_then(|l| l.first())
        .map(|m| m.id.clone());
    if let Some(id) = id {
        let _ = gui.update(Message::StartReply(id));
    }
    assert!(gui.replying.is_none());
}

#[test]
fn people_and_groups_in_the_demo() {
    use social::{Op, SocialMsg as S, Window};
    let mut gui = demo();
    let send = |gui: &mut Gui, m: S| {
        let _ = gui.update(Message::Social(m));
        let _ = gui.view();
    };
    // Nickname and note: only ours, and only once the note has arrived.
    let _ = gui.update(Message::OpenProfile {
        user_id: "901".into(),
        guild_id: None,
    });
    send(&mut gui, S::NicknameInput("Giu\n".repeat(30)));
    send(&mut gui, S::Run(Op::Nickname("901".into(), "Giu".into())));
    assert_eq!(gui.store.nickname("901"), Some("Giu"));
    // Not a friend: no nickname.
    send(&mut gui, S::Run(Op::Nickname("906".into(), "x".into())));
    assert_eq!(gui.store.nickname("906"), None);

    // Blocking asks first; then the messages are hidden.
    gui.social_open(Window::Block {
        user_id: "902".into(),
        name: "Marco".into(),
    });
    let _ = gui.view();
    send(&mut gui, S::Close);
    assert!(!gui.store.is_hidden("902"));
    send(&mut gui, S::Run(Op::Block("902".into())));
    assert!(gui.store.is_hidden("902") && !gui.store.is_friend("902"));
    // Never ourselves.
    send(&mut gui, S::Run(Op::Block("900".into())));
    assert!(!gui.store.is_hidden("900"));

    // A group: two friends at least, only friends.
    send(&mut gui, S::NewGroup(Some("906".into())));
    for id in ["901", "903", "903", "903"] {
        send(&mut gui, S::Choose(id.into()));
    }
    assert!(matches!(&gui.social.window,
        Some(Window::Friends { chosen, .. }) if chosen == &["901", "903"]));
    send(&mut gui, S::Run(Op::Create(vec!["901".into()])));
    assert!(gui.social.window.is_some(), "one person is not a group");
    send(&mut gui, S::Run(Op::Create(vec!["901".into(), "903".into()])));
    assert!(gui.social.window.is_none());

    // An invite in a message opens the window, not the browser.
    let _ = gui.update(Message::OpenLink("https://discord.gg/rust-it".into()));
    assert!(gui.link_prompt.is_none());
    let _ = gui.view();
    assert!(matches!(&gui.social.window, Some(Window::Join { invite: Some(i), .. }) if i.code == "rust-it"));
    // Another text: what was found no longer counts.
    send(&mut gui, S::InviteInput("nothing valid".into()));
    assert!(matches!(
        &gui.social.window,
        Some(Window::Join { invite: None, .. })
    ));
    let servers = gui.store.guilds.len();
    send(&mut gui, S::Run(Op::Join("rust-it".into())));
    assert_eq!(gui.store.guilds.len(), servers);
}

#[test]
fn bots_in_the_demo() {
    use bots::BotMsg as B;
    let mut gui = demo();
    let _ = gui.update(Message::OpenChannel(crate::demo::UNREAD_CHANNEL.into()));
    let send = |gui: &mut Gui, m: B| {
        let _ = gui.update(Message::Bot(m));
        let _ = gui.view();
    };
    // The list follows what is written, and closes.
    let _ = gui.update(Message::ComposerChanged("/".into()));
    assert!(gui.bots.listing());
    let _ = gui.view();
    let _ = gui.update(Message::ComposerChanged("/nothing like this".into()));
    assert!(!gui.bots.listing());
    let _ = gui.update(Message::ComposerChanged("/jo".into()));
    // Enter takes the command, and does not send the text.
    let before = gui.store.messages[crate::demo::UNREAD_CHANNEL].len();
    let _ = gui.update(Message::Send);
    assert!(gui.bots.writing() && gui.composer.is_empty());
    assert_eq!(gui.store.messages[crate::demo::UNREAD_CHANNEL].len(), before);
    send(&mut gui, B::Write("friday".into()));
    send(&mut gui, B::Submit);
    assert!(gui.bots.writing(), "the role is missing");
    send(&mut gui, B::Give("Attack".into(), "Attack".into()));
    send(&mut gui, B::Submit);
    assert!(!gui.bots.writing());

    // Menus open and close; only one at a time.
    let menu = || B::Menu {
        message_id: "61017".into(),
        custom_id: "role".into(),
    };
    send(&mut gui, menu());
    send(&mut gui, B::MenuChoose("a".into()));
    send(&mut gui, menu());
    send(&mut gui, menu());
    send(
        &mut gui,
        B::Press {
            message_id: "61017".into(),
            custom_id: "not there".into(),
        },
    );

    // A form nobody asked for does not open.
    let _ = gui.bot_form(crate::demo::form("123"));
    assert!(!gui.bots.filling());

    // Only what only we see can be taken away like this.
    let there = |gui: &Gui, id: &str| gui.store.find_message(crate::demo::UNREAD_CHANNEL, id).is_some();
    send(&mut gui, B::Dismiss("61017".into()));
    send(&mut gui, B::Dismiss("61018".into()));
    assert!(there(&gui, "61017") && !there(&gui, "61018"));
}

#[test]
fn voting_in_the_demo() {
    use specials::SpecialMsg as S;
    let mut gui = demo();
    let _ = gui.update(Message::OpenChannel(crate::demo::UNREAD_CHANNEL.into()));
    let id = || "61010".to_string();
    let votes = |gui: &Gui| {
        let p = gui.store.open_poll("61010").unwrap();
        [1, 2].map(|a| p.votes(a))
    };
    // Nothing picked: nothing is voted.
    let _ = gui.update(Message::Special(S::Vote(id(), true)));
    assert_eq!(votes(&gui), [(4, false), (3, false)]);
    // One answer only: the second takes the place of the first.
    for answer in [1, 2] {
        let message_id = id();
        let _ = gui.update(Message::Special(S::Pick { message_id, answer }));
        let _ = gui.view();
    }
    let _ = gui.update(Message::Special(S::Vote(id(), true)));
    assert_eq!(votes(&gui), [(4, false), (4, true)]);
    let _ = gui.view();
    let _ = gui.update(Message::Special(S::Vote(id(), false)));
    assert_eq!(votes(&gui), [(4, false), (3, false)]);
}

#[test]
fn edit_and_delete_our_messages_in_the_demo() {
    let mut gui = demo();
    let _ = gui.update(Message::ComposerChanged("draft".into()));
    // Someone else's message: nothing happens.
    let _ = gui.update(Message::StartEdit("60008".into()));
    assert!(gui.editing.is_none());
    let _ = gui.update(Message::AskDelete("60008".into()));
    assert!(gui.confirm_delete.is_none());

    let _ = gui.update(Message::StartEdit("60007".into()));
    assert_eq!(gui.composer, "Next step is rendering images");
    let _ = gui.view();
    let _ = gui.update(Message::ComposerChanged("Next step: images".into()));
    let _ = gui.update(Message::Send);
    assert!(gui.editing.is_none());
    // The draft comes back after the edit.
    assert_eq!(gui.composer, "draft");
    let m = gui.store.find_message("1001", "60007").unwrap();
    assert_eq!(m.content, "Next step: images");
    assert!(m.edited_timestamp.is_some());

    // Esc leaves the edit without changes.
    let _ = gui.update(Message::StartEdit("60007".into()));
    let _ = gui.update(Message::ComposerChanged("nope".into()));
    let _ = gui.update(Message::ComposerEscape);
    assert_eq!(gui.composer, "draft");
    assert_eq!(
        gui.store.find_message("1001", "60007").unwrap().content,
        "Next step: images"
    );

    // Delete only after the confirmation.
    let _ = gui.update(Message::AskDelete("60007".into()));
    let _ = gui.view();
    let _ = gui.update(Message::CancelDelete);
    assert!(gui.store.find_message("1001", "60007").is_some());
    let _ = gui.update(Message::AskDelete("60007".into()));
    let _ = gui.update(Message::ConfirmDelete);
    assert!(gui.store.find_message("1001", "60007").is_none());
}

#[test]
fn reactions_in_the_demo() {
    let mut gui = demo();
    let crab = Emoji {
        id: None,
        name: Some("🦀".into()),
        animated: false,
    };
    let mine = |gui: &Gui, e: &Emoji| {
        gui.store
            .find_message("1001", "60008")
            .and_then(|m| m.reactions.iter().find(|r| r.emoji.same(e)))
            .map(|r| (r.count, r.me))
    };
    let _ = gui.update(Message::React {
        message_id: "60008".into(),
        emoji: crab.clone(),
        add: false,
    });
    assert_eq!(mine(&gui, &crab), Some((1, false)));
    // The same click twice changes nothing more.
    let _ = gui.update(Message::React {
        message_id: "60008".into(),
        emoji: crab.clone(),
        add: false,
    });
    assert_eq!(mine(&gui, &crab), Some((1, false)));

    // From the picker: a reaction, not text in the field.
    let _ = gui.update(Message::OpenReactionPicker("60008".into()));
    assert!(gui.picker.is_some());
    let _ = gui.update(Message::PickEmoji("🎉"));
    assert!(gui.composer.is_empty());
    assert!(gui.picker.is_none());
    let party = Emoji {
        id: None,
        name: Some("🎉".into()),
        animated: false,
    };
    assert_eq!(mine(&gui, &party), Some((1, true)));
    // A server emoji too.
    let _ = gui.update(Message::OpenReactionPicker("60008".into()));
    let _ = gui.update(Message::PickServerEmoji("cargo".into()));
    let cargo = Emoji {
        id: Some("123456790".into()),
        name: Some("cargo".into()),
        animated: false,
    };
    assert_eq!(mine(&gui, &cargo), Some((1, true)));
    // The composer's emoji button writes again.
    let _ = gui.update(Message::TogglePicker(picker::Tab::Emoji));
    let _ = gui.update(Message::PickEmoji("🦀"));
    assert_eq!(gui.composer, "🦀");
}

#[test]
fn dropped_files_are_limited_and_stay_in_their_channel() {
    let dir = std::env::temp_dir().join(format!("rico-drop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let small = dir.join("note.txt");
    std::fs::write(&small, b"hello").unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();

    let f = rt.block_on(compose::read_file(small.clone(), 1024)).unwrap();
    assert_eq!(f.name, "note.txt");
    assert_eq!(&f.bytes[..], b"hello");
    // Bigger than the room left, a folder, a missing file: refused.
    assert!(rt.block_on(compose::read_file(small.clone(), 4)).is_err());
    assert!(rt.block_on(compose::read_file(dir.clone(), 1024)).is_err());
    assert!(rt
        .block_on(compose::read_file(dir.join("missing"), 1024))
        .is_err());

    let mut gui = demo();
    let _ = gui.update(Message::FileRead(Ok(f.clone())));
    assert_eq!(gui.pending_files.len(), 1);
    let _ = gui.view();
    let _ = gui.update(Message::Send);
    assert!(gui.pending_files.is_empty());
    let last = gui.store.messages["1001"].last().unwrap();
    assert_eq!(last.attachments[0].filename, "note.txt");
    assert_eq!(last.attachments[0].size, 5);

    // At most 10 files.
    for _ in 0..rest::MAX_UPLOAD_FILES {
        let _ = gui.update(Message::FileRead(Ok(f.clone())));
    }
    assert_eq!(gui.pending_files.len(), rest::MAX_UPLOAD_FILES);
    let _ = gui.update(Message::FileDropped(small.clone()));
    assert_eq!(gui.reading_files, 0);
    // Another channel: the files are dropped, never sent there.
    let _ = gui.update(Message::OpenChannel("1003".into()));
    assert!(gui.pending_files.is_empty());
    // Where we cannot write, no file is read.
    let _ = gui.update(Message::OpenChannel("1004".into()));
    let _ = gui.update(Message::FileDropped(small));
    assert_eq!(gui.reading_files, 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_member_list_style_draws() {
    use crate::settings::MemberStyle;
    let mut gui = demo();
    // A server channel with its member list.
    let _ = gui.update(Message::OpenChannel("1001".into()));
    assert!(gui.store.member_lists.contains_key("100"));
    for style in MemberStyle::ALL {
        let _ = gui.update(Message::Setting(settings::Change::MemberStyle(style)));
        assert_eq!(gui.settings.member_style, style);
        let _ = gui.view();
    }
    // Compact: the search keeps at most 64 characters.
    let _ = gui.update(Message::MemberFilter("giu".into()));
    let _ = gui.view();
    let _ = gui.update(Message::MemberFilter("x".repeat(500)));
    assert_eq!(gui.member_filter.chars().count(), 64);
    // By activity: offline folded and unfolded.
    let _ = gui.update(Message::Setting(settings::Change::MemberStyle(
        MemberStyle::Activity,
    )));
    let _ = gui.update(Message::ToggleOfflineMembers);
    assert!(gui.offline_open);
    let _ = gui.view();
    let _ = gui.update(Message::ToggleOfflineMembers);
    assert!(!gui.offline_open);
    let _ = gui.update(Message::Setting(settings::Change::MemberStyle(
        MemberStyle::Classic,
    )));
}

#[test]
fn clicking_mentions_opens_the_person_or_the_role() {
    let mut gui = demo();
    // A role mention in #general: the role card with its members.
    let link = mention_link(Some(&Target::Role("7".into())), Some("100"));
    assert!(matches!(&link, Some(Message::OpenRole { role_id, .. }) if role_id == "7"));
    let _ = gui.update(link.unwrap());
    let v = gui.role_view.as_ref().expect("role card");
    assert_eq!(
        v.members.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
        ["901"]
    );
    // Giulia is online in the demo's member list.
    assert_eq!(v.online.len(), 1);
    assert!(!v.show_all);
    let _ = gui.view();
    // "See all" opens the whole list.
    let _ = gui.update(Message::RoleShowAll);
    assert!(gui.role_view.as_ref().is_some_and(|v| v.show_all));
    let _ = gui.view();
    // A name in the card opens the profile and closes the card.
    let _ = gui.update(Message::OpenProfile {
        user_id: "901".into(),
        guild_id: Some("100".into()),
    });
    assert!(gui.role_view.is_none());
    assert!(gui.profile.is_some());
    let _ = gui.update(Message::CloseProfile);

    // A user mention opens that person's profile with the server part.
    let link = mention_link(Some(&Target::User("902".into())), Some("100"));
    assert!(matches!(
        &link,
        Some(Message::OpenProfile { user_id, guild_id: Some(g) }) if user_id == "902" && g == "100"
    ));
    // No role card outside servers, nor for servers we are not in.
    assert!(mention_link(Some(&Target::Role("7".into())), None).is_none());
    let _ = gui.update(Message::OpenRole {
        guild_id: "999".into(),
        role_id: "7".into(),
    });
    assert!(gui.role_view.is_none());
    let _ = gui.update(Message::OpenRole {
        guild_id: "100".into(),
        role_id: "../x".into(),
    });
    assert!(gui.role_view.is_none());
    // Esc (CloseRole) closes it.
    let _ = gui.update(Message::OpenRole {
        guild_id: "100".into(),
        role_id: "6".into(),
    });
    let _ = gui.update(Message::CloseRole);
    assert!(gui.role_view.is_none());
}

#[test]
fn update_bar_and_settings() {
    use crate::update::{tests as up, Progress};
    let mut gui = demo();
    // Nothing to show by default; never checked in the demo.
    assert!(gui.update.banner().is_none());
    assert!(!gui.updates_on());
    let _ = gui.update(Message::UpdateCheck);
    assert!(matches!(gui.update.phase, updates::Phase::Idle));
    // Without the owner's keys the settings say so.
    if !crate::update::configured() {
        assert!(gui.update.status_line(true).contains("not"));
    }
    // The switch, on by default.
    assert!(Settings::default().check_updates);
    let _ = gui.update(Message::Setting(settings::Change::CheckUpdates(false)));
    assert!(!gui.settings.check_updates);
    let _ = gui.update(Message::Setting(settings::Change::CheckUpdates(true)));

    // A download in progress, then ready: the bar follows it.
    let key = up::test_key(3);
    let m = up::manifest_json("9.9.9", "stable", "2026-11-18T10:00:00Z");
    let v = crate::update::verify(&m, &up::sign(&key, &m), &[key.verifying_key().to_bytes()]).unwrap();
    gui.update.pending = Some(Box::new(v));
    gui.update.phase = updates::Phase::Downloading {
        version: "9.9.9".into(),
        done: 0,
        total: 1234,
    };
    gui.update_progress(Progress::Bytes {
        done: 617,
        total: 1234,
    });
    assert!(matches!(
        gui.update.phase,
        updates::Phase::Downloading { done: 617, .. }
    ));
    assert!(gui.update.banner().is_some());
    let _ = gui.view();
    gui.update_progress(Progress::Ready(std::path::PathBuf::from("rico-setup-9.9.9.exe")));
    assert!(matches!(gui.update.phase, updates::Phase::Ready { .. }));
    assert!(gui.update.status_line(true).contains("9.9.9") || !crate::update::configured());
    let _ = gui.view();
    // Closed with ×: hidden, but a known flaw is always shown.
    let _ = gui.update(Message::DismissUpdate);
    assert!(gui.update.banner().is_none());
    gui.update.insecure = true;
    assert!(gui.update.banner().is_some());
    // "Restart now" leaves the ready state (the installer is started
    // off the interface thread; here it fails: not Windows or no file).
    let _ = gui.update(Message::RestartToUpdate);
    assert!(matches!(gui.update.phase, updates::Phase::Installing));
    let _ = gui.update(Message::InstallerStarted(Err("test".into())));
    assert!(matches!(gui.update.phase, updates::Phase::Idle));
    // A failed download goes back to idle.
    gui.update_progress(Progress::Failed("network".into()));
    assert_eq!(gui.update.last, updates::LastCheck::CannotCheck);
    // After an update the installer starts Rico with --updated.
    let mut gui = demo();
    gui.update.updated_to = Some("0.18.0".into());
    assert!(gui.update.banner().is_some());
    let _ = gui.update(Message::DismissUpdate);
    assert!(gui.update.banner().is_none());
}

#[test]
fn voice_marks_in_the_demo() {
    use crate::store::VoiceMark as M;
    let mut gui = demo();
    let _ = gui.update(Message::SelectGuild(Some(0)));
    let marks = |gui: &Gui, id: &str| {
        gui.store
            .voice_status
            .get(id)
            .copied()
            .unwrap_or_default()
            .marks()
    };
    assert_eq!(marks(&gui, "902"), [M::SelfMute]);
    assert_eq!(marks(&gui, "903"), [M::ServerMute]);
    assert_eq!(marks(&gui, "904"), [M::SelfDeaf]);
    assert_eq!(marks(&gui, "905"), [M::SelfMute, M::ServerDeaf]);
    // Muted for us too: drawn in the channel list and the member list.
    let _ = gui.update(Message::ToggleUserMute("901".into()));
    let _ = gui.view();
    assert!(voice::marks(crate::store::VoiceFlags::default(), true, 13.0).is_some());
    assert!(voice::marks(crate::store::VoiceFlags::default(), false, 13.0).is_none());
}

#[test]
fn friends_view_in_the_demo() {
    use crate::discord::models::RelationKind;
    use crate::store::FriendsTab;
    use friends::{FriendsMsg, Op};
    let mut gui = demo();
    let _ = gui.update(Message::OpenFriends);
    assert!(gui.friends.open);
    assert_eq!(gui.guild, None);
    assert_eq!(gui.store.current, None);
    let _ = gui.view();
    // Giulia online, Marco idle, Sara offline.
    assert_eq!(gui.store.friends_in(FriendsTab::Online), ["901", "902"]);
    assert_eq!(gui.store.friends_in(FriendsTab::All), ["901", "902", "903"]);
    assert_eq!(gui.store.incoming_requests(), 1);
    for tab in [
        FriendsTab::All,
        FriendsTab::Pending,
        FriendsTab::Blocked,
        FriendsTab::Add,
    ] {
        let _ = gui.update(Message::Friends(FriendsMsg::Tab(tab)));
        let _ = gui.view();
    }
    // Accept Luca's request; a second click does nothing more.
    let _ = gui.update(Message::Friends(FriendsMsg::Do(Op::Accept("904".into()))));
    assert_eq!(gui.store.relation("904"), Some(RelationKind::Friend));
    let _ = gui.update(Message::Friends(FriendsMsg::Do(Op::Accept("904".into()))));
    assert_eq!(gui.store.relation("904"), Some(RelationKind::Friend));
    // Only an incoming request can be accepted.
    let _ = gui.update(Message::Friends(FriendsMsg::Do(Op::Accept("905".into()))));
    assert_eq!(gui.store.relation("905"), Some(RelationKind::Outgoing));
    // Removing a friend asks first; the confirmation removes.
    let _ = gui.update(Message::Friends(FriendsMsg::AskRemove(Some("903".into()))));
    let _ = gui.view();
    assert_eq!(gui.friends.confirm_remove.as_deref(), Some("903"));
    let _ = gui.update(Message::Friends(FriendsMsg::Do(Op::Remove("903".into()))));
    assert_eq!(gui.store.relation("903"), None);
    assert_eq!(gui.friends.confirm_remove, None);
    // Unknown people: nothing happens.
    let _ = gui.update(Message::Friends(FriendsMsg::Do(Op::Remove("77".into()))));
    // The demo sends no friend request, and says so.
    let _ = gui.update(Message::Friends(FriendsMsg::Input("Not A Username!".into())));
    let _ = gui.update(Message::Friends(FriendsMsg::SendRequest));
    assert!(gui.friends.add_result.as_ref().is_some_and(|(_, err)| *err));
    let _ = gui.update(Message::Friends(FriendsMsg::Input("new.friend".into())));
    let _ = gui.update(Message::Friends(FriendsMsg::SendRequest));
    assert!(gui.friends.add_result.as_ref().is_some_and(|(_, err)| !*err));
    assert!(!gui.friends.sending);
    // Opening a conversation leaves the view; a new friend from Discord shows up.
    let _ = gui.update(Message::MessageUser("901".into()));
    assert!(!gui.friends.open);
    assert_eq!(gui.store.current.as_deref(), Some("5001"));
    let _ = gui.update(Message::Gateway(GatewayEvent::RelationshipRemove("901".into())));
    assert_eq!(gui.store.relation("901"), None);
}

#[test]
fn right_click_menu_on_people() {
    use context::UserAction as A;
    let mut gui = demo();
    let open = |gui: &mut Gui, user: &str, guild: Option<&str>| {
        let _ = gui.update(Message::OpenUserMenu {
            user_id: user.into(),
            guild_id: guild.map(str::to_string),
            at: iced::Point::new(10.0, 10.0),
        });
        gui.user_menu
            .as_ref()
            .map(|m| m.actions.clone())
            .unwrap_or_default()
    };

    // Giulia in #general: profile, mention, message, mute for us, copy;
    // no moderation in a server where we have no such permission.
    let actions = open(&mut gui, "901", Some("100"));
    for a in [
        A::Profile,
        A::Mention,
        A::Message,
        A::LocalMute(true),
        A::CopyName,
        A::CopyId,
    ] {
        assert!(actions.contains(&a), "{a:?}");
    }
    assert!(!actions.iter().any(|a| matches!(a, A::Kick | A::Ban | A::Timeout)));
    let _ = gui.view();
    // Her volume, only for us, is set from the menu itself.
    assert!(gui.user_menu.as_ref().is_some_and(|m| m.volume));
    let _ = gui.update(Message::UserVolume {
        user_id: "901".into(),
        percent: 150.0,
    });
    assert!((gui.settings.audio.user_volume("901") - 1.5).abs() < 1e-6);
    assert!(gui.user_menu.is_some(), "the slider does not close the menu");
    let _ = gui.update(Message::UserVolume {
        user_id: "901".into(),
        percent: 100.0,
    });
    assert!((gui.settings.audio.user_volume("901") - 1.0).abs() < 1e-6);
    assert!(
        !gui.settings.audio.user_volumes.contains_key("901"),
        "100% is not kept"
    );
    // "Message": our conversation with her opens.
    let _ = gui.update(Message::UserAction(A::Message));
    assert!(gui.user_menu.is_none());
    assert_eq!(gui.store.current.as_deref(), Some("5001"));

    // Ourselves: no message to ourselves, no mute.
    let actions = open(&mut gui, "900", Some("100"));
    assert!(!actions.contains(&A::Message) && !actions.iter().any(|a| matches!(a, A::LocalMute(_))));
    assert!(
        gui.user_menu.as_ref().is_some_and(|m| !m.volume),
        "no volume for ourselves"
    );
    let _ = gui.update(Message::CloseUserMenu);
    assert!(gui.user_menu.is_none());

    // Our own server: moderation of Marco, kick asks for a confirmation
    // in his card.
    let _ = gui.update(Message::OpenChannel("2001".into()));
    let actions = open(&mut gui, "902", Some("200"));
    for a in [A::Timeout, A::Kick, A::Ban] {
        assert!(actions.contains(&a), "{a:?}");
    }
    // Kick: a small confirmation window, no user card.
    let _ = gui.update(Message::UserAction(A::Kick));
    assert!(gui.profile.is_none());
    let p = gui.mod_popup.as_ref().expect("confirmation");
    assert_eq!((p.user_id.as_str(), p.guild_id.as_str()), ("902", "200"));
    assert_eq!(p.step, context::ModStep::Confirm(ModAction::Kick));
    let _ = gui.view();
    let _ = gui.update(Message::CloseModPopup);
    assert!(gui.mod_popup.is_none());
    // Timeout: first the length, then the confirmation.
    let _ = open(&mut gui, "902", Some("200"));
    let _ = gui.update(Message::UserAction(A::Timeout));
    assert_eq!(
        gui.mod_popup.as_ref().map(|p| p.step.clone()),
        Some(context::ModStep::Timeout)
    );
    let _ = gui.view();
    let _ = gui.update(Message::PickModTimeout(300));
    assert_eq!(
        gui.mod_popup.as_ref().map(|p| p.step.clone()),
        Some(context::ModStep::Confirm(ModAction::Timeout(Some(300))))
    );
    let _ = gui.update(Message::ConfirmModPopup);
    assert!(gui.mod_popup.is_none());
    // The answer (in the demo, at once) goes to the status bar.
    let _ = gui.update(Message::Moderated {
        user_id: "902".into(),
        guild_id: "200".into(),
        action: ModAction::Timeout(Some(300)),
        result: Ok(()),
    });
    assert!(gui
        .status
        .as_ref()
        .is_some_and(|(s, error)| !error && !s.is_empty()));
    // A length can be picked only on the lengths step.
    let _ = open(&mut gui, "902", Some("200"));
    let _ = gui.update(Message::UserAction(A::Ban));
    let _ = gui.update(Message::PickModTimeout(60));
    assert_eq!(
        gui.mod_popup.as_ref().map(|p| p.step.clone()),
        Some(context::ModStep::Confirm(ModAction::Ban))
    );
    let _ = gui.update(Message::CloseModPopup);

    // Local mute from the menu, and back.
    let _ = open(&mut gui, "902", Some("200"));
    let _ = gui.update(Message::UserAction(A::LocalMute(true)));
    assert!(gui.settings.audio.muted_users.contains("902"));
    assert_eq!(
        open(&mut gui, "902", Some("200"))
            .iter()
            .find(|a| matches!(a, A::LocalMute(_))),
        Some(&A::LocalMute(false))
    );
    let _ = gui.update(Message::UserAction(A::LocalMute(false)));
    assert!(!gui.settings.audio.muted_users.contains("902"));

    // An action not in the menu does nothing; bad IDs and unknown servers.
    let _ = open(&mut gui, "900", Some("200"));
    let _ = gui.update(Message::UserAction(A::Ban));
    assert!(gui.profile.is_none());
    assert!(open(&mut gui, "../x", None).is_empty());
    let _ = gui.update(Message::CloseUserMenu);
    let actions = open(&mut gui, "902", Some("999"));
    assert!(gui.user_menu.as_ref().is_some_and(|m| m.guild_id.is_none()));
    assert!(!actions.iter().any(|a| matches!(a, A::Kick | A::Ban | A::Timeout)));
    // One menu at a time.
    let _ = gui.update(Message::OpenMessageMenu("60008".into(), iced::Point::ORIGIN));
    assert!(gui.user_menu.is_none());
}

#[test]
fn server_menu_in_the_demo() {
    use context::ServerAction as A;
    let mut gui = demo();
    assert_eq!(gui.store.guild_mentions("100"), 2);
    let _ = gui.update(Message::OpenServerMenu {
        guild_id: "100".into(),
        at: iced::Point::new(10.0, 10.0),
    });
    let actions = gui.server_menu.as_ref().map(|m| m.actions.clone()).unwrap();
    assert_eq!(actions[0], A::MarkRead);
    assert!(actions.contains(&A::Mute(true)) && actions.contains(&A::CopyId));
    let _ = gui.view();
    let _ = gui.update(Message::ServerAction(A::MarkRead));
    assert!(gui.server_menu.is_none());
    assert_eq!(gui.store.guild_mentions("100"), 0);
    assert!(!gui.store.guild_has_unread("100"));
    // Muted for us, then unmuted (only locally in the demo).
    let _ = gui.update(Message::OpenServerMenu {
        guild_id: "100".into(),
        at: iced::Point::ORIGIN,
    });
    let _ = gui.update(Message::ServerAction(A::Mute(true)));
    assert!(gui.store.guild_muted("100"));
    let _ = gui.update(Message::OpenServerMenu {
        guild_id: "100".into(),
        at: iced::Point::ORIGIN,
    });
    assert!(gui
        .server_menu
        .as_ref()
        .unwrap()
        .actions
        .contains(&A::Mute(false)));
    // An action the menu did not offer does nothing.
    let _ = gui.update(Message::ServerAction(A::MarkRead));
    assert!(gui.store.guild_muted("100"));
    let _ = gui.update(Message::CloseServerMenu);
    // An unknown server opens no menu.
    let _ = gui.update(Message::OpenServerMenu {
        guild_id: "999".into(),
        at: iced::Point::ORIGIN,
    });
    assert!(gui.server_menu.is_none());
}

#[test]
fn leaving_asks_first() {
    let mut gui = demo();
    // A server we do not own (the demo's Homelab).
    let _ = gui.update(Message::OpenServerMenu {
        guild_id: "200".into(),
        at: iced::Point::ORIGIN,
    });
    let has_leave = gui
        .server_menu
        .as_ref()
        .is_some_and(|m| m.actions.contains(&context::ServerAction::Leave));
    if has_leave {
        let _ = gui.update(Message::ServerAction(context::ServerAction::Leave));
        assert!(gui.server_menu.as_ref().is_some_and(|m| m.confirm_leave));
        let _ = gui.view();
        let _ = gui.update(Message::ConfirmLeaveServer);
        assert!(gui.server_menu.is_none());
        assert_eq!(gui.store.guilds.len(), 3, "nothing is sent in the demo");
    }
}

#[test]
fn demo_opens_on_general() {
    let gui = demo();
    assert_eq!(gui.store.current.as_deref(), Some("1001"));
    // The demo image is generated locally, no download.
    assert!(matches!(
        gui.previews.get(crate::demo::DEMO_IMAGE_URL),
        Some(Preview::Ready(_))
    ));
    assert_eq!(gui.downloads, 0);
    // The mentions waiting in the demo (#help 2, #storage 1, a group 3).
    assert_eq!(gui.title(), "(6) #general · Rust Community — Rico");
    let _ = gui.view();
}

#[test]
fn stream_preview_from_the_live_badge() {
    let mut gui = demo();
    // Giulia and Marco are streaming in the demo's voice channel, Sara not.
    assert_eq!(gui.store.stream_key("901").as_deref(), Some("guild:100:1021:901"));
    assert_eq!(gui.store.stream_key("902").as_deref(), Some("guild:100:1021:902"));
    assert!(gui.store.stream_key("903").is_none());
    let _ = gui.view();
    let s = stream::StreamRef {
        guild_id: Some("100".into()),
        channel_id: "1021".into(),
        user_id: "901".into(),
    };
    let _ = gui.update(Message::OpenStreamPreview(s.clone()));
    let url = gui
        .stream_view
        .as_ref()
        .and_then(|v| v.image_url())
        .unwrap()
        .to_string();
    assert!(matches!(gui.small_images.get(&url), Some(Preview::Ready(_))));
    let _ = gui.view();
    // Too soon to ask again.
    assert!(!gui.stream_view.as_ref().unwrap().can_refresh());
    // A late answer for another stream does not touch the card.
    let other = stream::StreamRef {
        user_id: "902".into(),
        ..s
    };
    let _ = gui.update(Message::StreamPreviewLoaded {
        stream: other,
        result: Ok(None),
    });
    assert!(gui.stream_view.as_ref().unwrap().image_url().is_some());
    // The stream ends while the card is open: no crash, the card says so.
    gui.store.streaming.remove("901");
    let _ = gui.view();
    let _ = gui.update(Message::CloseStreamPreview);
    assert!(gui.stream_view.is_none());
}

#[test]
fn server_folders_in_the_demo() {
    use crate::store::RailEntry;
    let mut gui = demo();
    // Rust Community alone, then the "Hobby" folder with the other two.
    let rail = gui.store.rail();
    assert!(matches!(rail[0], RailEntry::Guild(0)));
    let RailEntry::Folder { id, guilds, name, .. } = &rail[1] else {
        panic!("no folder")
    };
    assert_eq!((name.as_deref(), guilds.as_slice()), (Some("Hobby"), &[1, 2][..]));
    let id = *id;
    let _ = gui.view();
    let _ = gui.update(Message::ToggleFolder(id));
    assert!(gui.open_folders.contains(&id));
    let _ = gui.view();
    // Editor: Rust Community into the folder, rename, save (demo: only here).
    let _ = gui.update(Message::OpenFolderEditor);
    let _ = gui.view();
    let _ = gui.update(Message::FolderEdit(folders::Edit::Move(
        "100".into(),
        folders::Target::Folder(id, "Hobby".into()),
    )));
    let _ = gui.update(Message::FolderEdit(folders::Edit::Rename(id, "Tutto".into())));
    let _ = gui.view();
    let _ = gui.update(Message::SaveFolders);
    assert!(gui.folder_editor.is_none());
    let rail = gui.store.rail();
    assert_eq!(rail.len(), 1);
    assert!(
        matches!(&rail[0], RailEntry::Folder { name, guilds, .. } if name.as_deref() == Some("Tutto") && guilds.len() == 3)
    );
    // A settings update from another device (partial, folders only) wins.
    let mut gf = crate::discord::folders::GuildFolders::default();
    gf.normalize(&gui.store.guild_ids());
    let proto = crate::discord::folders::encode_folders_update(&gf);
    let ev: gateway::SettingsProtoUpdate = serde_json::from_value(serde_json::json!({
        "settings": {"type": 1, "proto": proto}, "partial": true
    }))
    .unwrap();
    let _ = gui.update(Message::Gateway(GatewayEvent::SettingsProto(ev)));
    assert_eq!(gui.store.rail().len(), 3);
}

#[test]
fn settings_window_in_the_demo() {
    let mut gui = demo();
    let _ = gui.update(Message::OpenSettings);
    assert!(gui.settings_panel.is_some());
    for section in [
        settings::Section::Account,
        settings::Section::Appearance,
        settings::Section::Accessibility,
        settings::Section::Voice,
        settings::Section::TextImages,
        settings::Section::Language,
        settings::Section::Shortcuts,
        settings::Section::About,
    ] {
        let _ = gui.update(Message::SettingsSection(section));
        let _ = gui.view();
    }
    // Compact messages, 12-hour clock, no images, no reactions: still drawn.
    for change in [
        settings::Change::Compact(true),
        settings::Change::Clock24h(false),
        settings::Change::ShowImages(false),
        settings::Change::ShowReactions(false),
        settings::Change::Autoplay(false),
        settings::Change::OutputVolume(150.0),
    ] {
        let _ = gui.update(Message::Setting(change));
    }
    assert!(gui.settings.compact && !gui.settings.show_images);
    assert_eq!(gui.settings.audio.output_volume, 1.5);
    let _ = gui.update(Message::CloseSettings);
    assert!(gui.settings_panel.is_none());
    let _ = gui.view();
    // Each theme can be drawn; back to the dark one for the other tests.
    for theme in ThemeChoice::ALL {
        let _ = gui.update(Message::Setting(settings::Change::Theme(theme)));
        let _ = gui.view();
    }
    let _ = gui.update(Message::Setting(settings::Change::Theme(ThemeChoice::Light)));
    assert_eq!(style::pal::bg(), style::colors_of(ThemeChoice::Light, true).bg);
    let _ = gui.update(Message::Setting(settings::Change::Theme(ThemeChoice::Dark)));
    anim::set_autoplay(true);
}

#[test]
fn message_menu_in_the_demo() {
    let mut gui = demo();
    // Someone else's message: no edit or delete.
    let _ = gui.update(Message::OpenMessageMenu(
        "60008".into(),
        iced::Point::new(10.0, 20.0),
    ));
    let menu = gui.message_menu.clone().expect("menu");
    assert!(menu.reply && menu.copy_text && !menu.edit && !menu.delete);
    let mine = "60007".to_string();
    let _ = gui.update(Message::OpenMessageMenu(
        mine.clone(),
        iced::Point::new(10.0, 20.0),
    ));
    let menu = gui.message_menu.clone().expect("menu");
    assert!(menu.reply && menu.edit && menu.delete);
    let _ = gui.view();
    let _ = gui.update(Message::MessageAction(context::Action::Reply));
    assert!(gui.message_menu.is_none());
    assert!(gui.replying.is_some());
    // Delete asks for the confirmation first, as from the bar.
    let _ = gui.update(Message::OpenMessageMenu(mine.clone(), iced::Point::ORIGIN));
    let _ = gui.update(Message::MessageAction(context::Action::Delete));
    assert_eq!(gui.confirm_delete.as_deref(), Some(mine.as_str()));
    // Unknown messages open nothing; Esc-like close.
    let _ = gui.update(Message::OpenMessageMenu("nope".into(), iced::Point::ORIGIN));
    assert!(gui.message_menu.is_none());
    let _ = gui.update(Message::OpenMessageMenu(mine, iced::Point::ORIGIN));
    let _ = gui.update(Message::CloseMessageMenu);
    assert!(gui.message_menu.is_none());
}

#[test]
fn status_menu_in_the_demo() {
    use crate::discord::folders::Presence;
    let mut gui = demo();
    let _ = gui.update(Message::OpenStatusMenu);
    assert!(gui.status_menu.is_some());
    let _ = gui.view();
    let _ = gui.update(Message::SetPresence(Presence::DoNotDisturb));
    let status_of = |g: &Gui| {
        g.store
            .my_status
            .as_ref()
            .map(crate::discord::folders::StatusSettings::presence)
    };
    assert_eq!(status_of(&gui), Some(Presence::DoNotDisturb));
    let _ = gui.update(Message::OpenStatusMenu);
    let _ = gui.update(Message::StatusEdit(presence::Edit::Text(" At work ".into())));
    let _ = gui.update(Message::SaveCustomStatus);
    assert!(gui.status_menu.is_none());
    let custom = |g: &Gui| g.store.my_status.as_ref().and_then(|s| s.custom.clone());
    assert_eq!(custom(&gui).map(|c| c.text), Some("At work".to_string()));
    // The status stays when the custom status changes.
    assert_eq!(status_of(&gui), Some(Presence::DoNotDisturb));
    let _ = gui.view();
    let _ = gui.update(Message::OpenStatusMenu);
    let _ = gui.update(Message::ClearCustomStatus);
    assert_eq!(custom(&gui), None);
    let _ = gui.update(Message::OpenStatusMenu);
    let _ = gui.update(Message::CloseStatusMenu);
    assert!(gui.status_menu.is_none());
}

#[test]
fn watching_a_stream_in_the_demo() {
    let mut gui = demo();
    let s = stream::StreamRef {
        guild_id: Some("100".into()),
        channel_id: "1021".into(),
        user_id: "901".into(),
    };
    let _ = gui.update(Message::OpenStreamPreview(s));
    let _ = gui.update(Message::WatchStream);
    // Watching needs the voice channel: joined, microphone off.
    assert_eq!(gui.voice.as_ref().map(|v| v.channel_id.as_str()), Some("1021"));
    assert!(gui.stream_view.is_none());
    let w = gui.watching.current().expect("watching");
    assert_eq!(w.key, "guild:100:1021:901");
    // The demo's moving picture arrives.
    let mut waited = 0;
    while !w.frames.has_picture() {
        std::thread::sleep(std::time::Duration::from_millis(10));
        waited += 1;
        assert!(waited < 300, "no picture");
    }
    assert_eq!(w.frames.size(), Some((640, 360)));
    // The people next to the stream: their volume and menu are there.
    let _ = gui.update(Message::ToggleWatchMembers);
    let _ = gui.view();
    let _ = gui.update(Message::OpenUserMenu {
        user_id: "901".into(),
        guild_id: Some("100".into()),
        at: iced::Point::new(10.0, 10.0),
    });
    assert!(gui.user_menu.as_ref().is_some_and(|m| m.volume));
    // Esc is for the menu then, not for the stream (no mini player): the
    // stream does not get the keys while something is open over it.
    assert!(gui.popup_open() && !gui.watch_keys());
    let _ = gui.update(Message::CloseUserMenu);
    assert!(!gui.popup_open() && gui.watch_keys());
    // The same for a profile opened over the stream.
    let _ = gui.update(Message::OpenProfile {
        user_id: "901".into(),
        guild_id: Some("100".into()),
    });
    assert!(gui.profile.is_some() && !gui.watch_keys());
    let _ = gui.update(Message::CloseProfile);
    assert!(gui.watch_keys());
    let _ = gui.update(Message::ToggleWatchMembers);
    let _ = gui.view();
    // Volume: slider, arrow steps (up to 200%), mute keeps the level.
    let volume = |gui: &Gui| {
        gui.watching
            .current()
            .map(|w| (w.volume, w.effective_volume()))
            .unwrap()
    };
    let _ = gui.update(Message::StreamVolume(150.0));
    assert_eq!(volume(&gui), (1.5, 1.5));
    let _ = gui.update(Message::StreamVolumeStep(1));
    assert!((volume(&gui).0 - 1.6).abs() < 1e-6);
    for _ in 0..10 {
        let _ = gui.update(Message::StreamVolumeStep(1));
    }
    assert_eq!(volume(&gui), (2.0, 2.0));
    let _ = gui.update(Message::ToggleStreamSound("901".into()));
    assert_eq!(volume(&gui), (2.0, 0.0));
    let _ = gui.view();
    let _ = gui.update(Message::StreamVolumeStep(-1));
    assert!((volume(&gui).1 - 1.9).abs() < 1e-6, "a change unmutes");
    // While it plays the screen is kept on; not for the notice of the end.
    assert!(gui.screen_on.is_some());
    // Discord ends the stream: the view says so.
    let _ = gui.update(Message::Gateway(GatewayEvent::StreamDelete(
        serde_json::from_str(r#"{"stream_key": "guild:100:1021:901", "reason": "stream_full"}"#).unwrap(),
    )));
    assert!(matches!(
        gui.watching.current().unwrap().status,
        watch::Status::Ended(_)
    ));
    let _ = gui.view();
    // It stays on screen with why it ended, then closes by itself and the
    // status bar says so; we stay in the voice channel.
    assert!(gui.screen_on.is_none());
    let _ = gui.update(Message::CloseEndedStreams);
    assert_eq!(gui.watching.len(), 1, "closed before it could be read");
    gui.watching.current_mut().unwrap().ended_at = std::time::Instant::now().checked_sub(watch::ENDED_SHOWN);
    let _ = gui.update(Message::CloseEndedStreams);
    assert!(gui.watching.is_empty(), "an ended stream stays open");
    let said = |(s, error): &(String, bool)| (s.contains("full") || s.contains("piena")) && !error;
    assert!(gui.status.as_ref().is_some_and(said));
    assert!(gui.voice.is_some());
    let _ = gui.view();
    // Leaving the channel also stops watching.
    let _ = gui.update(Message::OpenStreamPreview(stream::StreamRef {
        guild_id: Some("100".into()),
        channel_id: "1021".into(),
        user_id: "901".into(),
    }));
    let _ = gui.update(Message::WatchStream);
    // The next stream starts at the last volume chosen.
    assert!((gui.watching.current().unwrap().volume - 1.9).abs() < 1e-6);
    let _ = gui.update(Message::LeaveVoice);
    assert!(gui.watching.is_empty());
}

#[test]
fn hovering_someone_streaming_shows_the_small_preview() {
    let mut gui = demo();
    let s = stream::StreamRef {
        guild_id: Some("100".into()),
        channel_id: "1021".into(),
        user_id: "901".into(),
    };
    let _ = gui.update(Message::HoverStream(s.clone()));
    let p = gui.hover_previews.get("guild:100:1021:901").expect("asked");
    let url = p.image_url().unwrap().to_string();
    assert!(matches!(gui.small_images.get(&url), Some(Preview::Ready(_))));
    let asked = p.asked;
    let _ = gui.view();
    // Hovering again soon after does not ask again.
    let _ = gui.update(Message::HoverStream(s.clone()));
    assert_eq!(gui.hover_previews.get("guild:100:1021:901").unwrap().asked, asked);
    // Someone not streaming, or a made-up stream: nothing is asked.
    let _ = gui.update(Message::HoverStream(stream::StreamRef {
        user_id: "903".into(),
        ..s.clone()
    }));
    let _ = gui.update(Message::HoverStream(stream::StreamRef {
        channel_id: "1023".into(),
        ..s.clone()
    }));
    assert_eq!(gui.hover_previews.len(), 1);
    // An answer from Discord updates the small preview.
    let _ = gui.update(Message::StreamPreviewLoaded {
        stream: s.clone(),
        result: Ok(None),
    });
    assert!(matches!(
        gui.hover_previews.get("guild:100:1021:901").unwrap().state,
        stream::PreviewState::Unavailable
    ));
    // A click on them in the list watches the stream directly.
    let _ = gui.update(Message::WatchStreamOf(s));
    assert!(!gui.watching.is_empty());
    let _ = gui.view();
}

#[test]
fn stream_window_people_and_full_screen() {
    let mut gui = demo();
    let s = stream::StreamRef {
        guild_id: Some("100".into()),
        channel_id: "1021".into(),
        user_id: "901".into(),
    };
    let _ = gui.update(Message::OpenStreamPreview(s.clone()));
    let _ = gui.update(Message::WatchStream);
    assert!(!gui.watching.is_empty());
    // The people of the channel, with their microphone and sound.
    assert!(gui
        .store
        .voice_status
        .get("902")
        .is_some_and(|f| f.muted() && !f.deafened()));
    assert!(gui.store.voice_status.get("901").is_some_and(|f| !f.muted()));
    // The people on the left; the people button hides them.
    assert!(gui.watch_members);
    let _ = gui.view();
    let _ = gui.update(Message::ToggleWatchMembers);
    assert!(!gui.watch_members);
    let _ = gui.view();
    let _ = gui.update(Message::ToggleWatchMembers);
    // The stream already watched: nothing restarts.
    let attempt = gui.watching.current().unwrap().attempt;
    let _ = gui.update(Message::WatchStreamOf(s));
    assert_eq!(gui.watching.current().unwrap().attempt, attempt);
    // Full screen: button or F11, then Esc leaves it before stopping.
    let _ = gui.update(Message::ToggleFullscreen);
    assert!(gui.fullscreen);
    let _ = gui.view();
    let _ = gui.update(Message::WatchControls(true));
    assert!(gui.watching.current().unwrap().controls_shown);
    let _ = gui.view();
    let _ = gui.update(Message::WatchEscape);
    assert!(!gui.fullscreen);
    assert!(!gui.watching.is_empty());
    // Esc again: the mini player, watching goes on over the rest of Rico.
    let _ = gui.update(Message::WatchEscape);
    assert!(gui.watching.current().unwrap().minimized);
    let _ = gui.view();
    let _ = gui.update(Message::OpenChannel("1001".into()));
    assert!(gui.watching.current().is_some_and(|w| w.minimized));
    // A click on it: big again.
    let _ = gui.update(Message::ExpandStream);
    assert!(!gui.watching.current().unwrap().minimized);
    // The mini player button, then the LIVE badge of the same stream.
    let _ = gui.update(Message::MinimizeStream);
    let _ = gui.update(Message::WatchStreamOf(stream::StreamRef {
        guild_id: Some("100".into()),
        channel_id: "1021".into(),
        user_id: "901".into(),
    }));
    assert!(!gui.watching.current().unwrap().minimized);
    // Marco streams too: shown over the video, a click watches him too,
    // side by side (none in focus); a click on his puts him in focus.
    let w = gui.watching.current().unwrap();
    let others = watch::other_streams(w, &gui.store);
    assert_eq!(others.len(), 1);
    assert_eq!(others[0].user_id, "902");
    assert!(gui.hover_previews.contains_key("guild:100:1021:902"));
    let _ = gui.view();
    let _ = gui.update(Message::WatchStreamOf(others[0].clone()));
    assert_eq!(gui.watching.len(), 2);
    assert!(gui.watching.focused().is_none());
    assert!(gui.call_shown());
    let _ = gui.view();
    let _ = gui.update(Message::FocusStream(Some("902".into())));
    assert_eq!(gui.watching.current().unwrap().stream.user_id, "902");
    let _ = gui.view();
    // Its sound, from the side-by-side view, only for him.
    let _ = gui.update(Message::ToggleStreamSound("901".into()));
    assert!(gui.watching.of("901").unwrap().muted);
    assert!(!gui.watching.of("902").unwrap().muted);
    // Back side by side; × on one leaves the other.
    let _ = gui.update(Message::FocusStream(None));
    assert!(gui.watching.focused().is_none());
    let _ = gui.update(Message::StopWatchingOf("901".into()));
    assert_eq!(gui.watching.len(), 1);
    let _ = gui.update(Message::WatchStreamOf(others[0].clone()));
    assert_eq!(gui.watching.len(), 1);
    let _ = gui.update(Message::WatchStreamOf(stream::StreamRef {
        guild_id: Some("100".into()),
        channel_id: "1021".into(),
        user_id: "901".into(),
    }));
    let _ = gui.update(Message::FocusStream(Some("902".into())));
    let _ = gui.update(Message::MinimizeStream);
    let _ = gui.view();
    let _ = gui.update(Message::ExpandStream);
    assert!(!gui.watching.current().unwrap().minimized);
    // Two quick clicks on the video: full screen; one click: nothing.
    let _ = gui.update(Message::VideoPressed);
    assert!(!gui.fullscreen);
    let _ = gui.update(Message::VideoPressed);
    assert!(gui.fullscreen);
    // Whatever closes the stream also leaves full screen.
    let _ = gui.update(Message::LeaveVoice);
    assert!(gui.watching.is_empty());
    assert!(!gui.fullscreen);
    // The mini player's × stops watching: every stream, since it shows
    // one but all of them play (their sound included).
    let _ = gui.update(Message::JoinVoice("1021".into()));
    let _ = gui.update(Message::OpenStreamPreview(stream::StreamRef {
        guild_id: Some("100".into()),
        channel_id: "1021".into(),
        user_id: "901".into(),
    }));
    let _ = gui.update(Message::WatchStream);
    let _ = gui.update(Message::WatchStreamOf(others[0].clone()));
    assert_eq!(gui.watching.len(), 2);
    let _ = gui.update(Message::MinimizeStream);
    let _ = gui.update(Message::StopWatching);
    assert!(gui.watching.is_empty(), "streams left playing out of sight");
    // Big, "Stop watching" stops only the one in focus.
    let _ = gui.update(Message::WatchStreamOf(stream::StreamRef {
        guild_id: Some("100".into()),
        channel_id: "1021".into(),
        user_id: "901".into(),
    }));
    let _ = gui.update(Message::WatchStreamOf(others[0].clone()));
    let _ = gui.update(Message::FocusStream(Some("902".into())));
    let _ = gui.update(Message::StopWatching);
    assert!(gui.watching.watches("901") && !gui.watching.watches("902"));
    let _ = gui.update(Message::StopWatching);
    assert!(gui.watching.is_empty());
    // Without a stream, F11 does nothing.
    let _ = gui.update(Message::ToggleFullscreen);
    assert!(!gui.fullscreen);
}

#[test]
fn stream_controls_hide_when_the_mouse_stays_still() {
    use std::time::{Duration, Instant};
    let s = stream::StreamRef {
        guild_id: Some("100".into()),
        channel_id: "1021".into(),
        user_id: "901".into(),
    };
    let mut w = watch::WatchUi::new(s, "key".into(), true, 1.0);
    let start = Instant::now();
    w.mouse_moved(start);
    assert!(w.needs_idle_timer());
    // Right after a move the next moves are not listened to (each would
    // rebuild the window); a second later they are again.
    assert!(!w.track_moves);
    w.hide_if_idle(start + Duration::from_millis(500));
    assert!(!w.track_moves);
    // Not yet: still shown, and listening to the mouse again.
    w.hide_if_idle(start + Duration::from_millis(1000));
    assert!(w.overlays);
    assert!(w.track_moves);
    // Still for longer than the delay: gone (the timer stops too).
    w.hide_if_idle(start + watch::OVERLAY_IDLE);
    assert!(!w.overlays);
    assert!(!w.needs_idle_timer());
    // Until the picture comes the cards stay anyway.
    assert!(w.overlays_visible());
    // The mouse over the controls keeps them.
    w.mouse_moved(start);
    w.controls_shown = true;
    w.hide_if_idle(start + Duration::from_secs(60));
    assert!(w.overlays);
    assert!(!w.needs_idle_timer());
    // The video is looked at 30 times a second while pictures come, 10
    // after about a second without one.
    assert_eq!(watch::next_poll(0), Duration::from_millis(33));
    assert_eq!(watch::next_poll(29), Duration::from_millis(33));
    assert_eq!(watch::next_poll(30), Duration::from_millis(100));
    // In the mini player there is no timer.
    w.controls_shown = false;
    w.minimized = true;
    assert!(!w.needs_idle_timer());
}

#[test]
fn permissions_in_the_interface() {
    let mut gui = demo();
    // Read-only channel: nothing is sent, not even a GIF.
    let _ = gui.update(Message::OpenChannel("1004".into()));
    let before = gui.store.messages.get("1004").map_or(0, Vec::len);
    let _ = gui.update(Message::ComposerChanged("hello".into()));
    let _ = gui.update(Message::Send);
    let _ = gui.send_text("https://tenor.com/view/x-1".into());
    assert_eq!(gui.store.messages.get("1004").map_or(0, Vec::len), before);
    let _ = gui.view();

    // Voice channel we cannot join: no join, an explanation.
    let _ = gui.update(Message::JoinVoice("1023".into()));
    assert!(gui.voice.is_none());
    assert!(gui.status.as_ref().is_some_and(|(_, error)| *error));
    let _ = gui.view();

    // The open channel becomes hidden: the client moves to a visible one.
    let _ = gui.update(Message::OpenChannel("1001".into()));
    let mut ch = gui.store.guilds[0]
        .channels
        .iter()
        .find(|c| c.id == "1001")
        .unwrap()
        .clone();
    ch.permission_overwrites =
        serde_json::from_str(r#"[{"id": "100", "type": 0, "allow": "0", "deny": "1024"}]"#).unwrap();
    let _ = gui.update(Message::Gateway(GatewayEvent::ChannelUpdate(Box::new(ch))));
    assert_ne!(gui.store.current.as_deref(), Some("1001"));
    assert!(gui.store.current.is_some());
    let _ = gui.view();
}

#[test]
fn navigation_and_sending() {
    let mut gui = demo();
    let _ = gui.update(Message::SelectGuild(Some(1)));
    assert_eq!(gui.store.current.as_deref(), Some("2001"));
    let _ = gui.view();

    let _ = gui.update(Message::SelectGuild(None));
    assert_eq!(gui.store.current.as_deref(), Some("5001"));
    let _ = gui.view();

    let _ = gui.update(Message::OpenChannel("1001".into()));
    let _ = gui.update(Message::ComposerChanged("  hello from the GUI  ".into()));
    let _ = gui.update(Message::Send);
    assert_eq!(
        gui.store.messages["1001"].last().unwrap().content,
        "hello from the GUI"
    );
    assert!(gui.composer.is_empty());

    let id = gui.store.messages["1001"][0].id.clone();
    let _ = gui.update(Message::HoverStart(id.clone()));
    assert_eq!(gui.hovered.as_deref(), Some(id.as_str()));
    let _ = gui.view();
    let _ = gui.update(Message::HoverEnd(id));
    assert!(gui.hovered.is_none());
}

#[test]
fn login_screen() {
    let mut gui = Gui::new(Options {
        demo_login: true,
        ..Default::default()
    })
    .0;
    assert_eq!(gui.screen, Screen::Login);
    let _ = gui.view();
    let _ = gui.update(Message::LoginTab(LoginTab::Token));
    let _ = gui.update(Message::TokenInput("Bot abc".into()));
    let _ = gui.update(Message::SubmitToken);
    assert!(gui.login.error.is_some());
    let _ = gui.view();
}

#[test]
fn previews_downloaded_a_few_at_a_time() {
    let mut gui = demo();
    let attachments: Vec<serde_json::Value> = (0..10)
        .map(|i| {
            serde_json::json!({
                "id": i.to_string(), "filename": format!("foto{i}.png"), "size": 1000,
                "url": format!("https://cdn.discordapp.com/attachments/1/{i}/foto.png"),
                "proxy_url": format!("https://media.discordapp.net/attachments/1/{i}/foto.png"),
                "content_type": "image/png", "width": 64, "height": 64
            })
        })
        .collect();
    let mut msg = crate::demo::local_message("1001", None, "", gui.store.messages.get("1001"));
    msg.attachments = serde_json::from_value(serde_json::Value::Array(attachments)).unwrap();
    gui.store.insert_message(msg);
    let _ = gui.request_previews();
    assert_eq!(gui.downloads, MAX_DOWNLOADS);
    let loading = gui
        .previews
        .values()
        .filter(|p| matches!(p, Preview::Loading))
        .count();
    assert_eq!(loading, MAX_DOWNLOADS);
    let _ = gui.view();

    // They start in attachment order: the seventh waits.
    let url = "https://media.discordapp.net/attachments/1/0/foto.png".to_string();
    let seventh = "https://media.discordapp.net/attachments/1/6/foto.png".to_string();
    assert!(matches!(gui.previews.get(&url), Some(Preview::Loading)));
    assert!(!gui.previews.contains_key(&seventh));

    // A failed download starts another one and leaves the file name.
    let _ = gui.update(Message::PreviewLoaded {
        url: url.clone(),
        result: Err("test".into()),
    });
    assert!(matches!(gui.previews.get(&url), Some(Preview::Failed)));
    assert!(matches!(gui.previews.get(&seventh), Some(Preview::Loading)));
    assert_eq!(gui.downloads, MAX_DOWNLOADS);
    let _ = gui.view();
}

#[test]
fn previews_of_old_messages_too() {
    let mut gui = demo();
    // An image followed by many text-only messages (as after loading the
    // older history by scrolling up).
    let mut msg = crate::demo::local_message("1001", None, "", gui.store.messages.get("1001"));
    msg.attachments = serde_json::from_value(serde_json::json!([{
        "id": "1", "filename": "vecchia.jpg", "size": 1000,
        "url": "https://cdn.discordapp.com/attachments/1/1/vecchia.jpg",
        "proxy_url": "https://media.discordapp.net/attachments/1/1/vecchia.jpg",
        "content_type": "image/jpeg", "width": 64, "height": 64
    }]))
    .unwrap();
    gui.store.insert_message(msg);
    for i in 0..120 {
        let m =
            crate::demo::local_message("1001", None, &format!("text {i}"), gui.store.messages.get("1001"));
        gui.store.insert_message(m);
    }
    let _ = gui.request_previews();
    let url = "https://media.discordapp.net/attachments/1/1/vecchia.jpg";
    assert!(matches!(gui.previews.get(url), Some(Preview::Loading)));
}

#[test]
fn the_picture_comes_from_the_chat_and_goes_back() {
    use flight::Step;
    let mut gui = demo();
    let picture = gui.store.messages["1001"]
        .iter()
        .flat_map(|m| m.attachments.iter())
        .find(|a| a.url == crate::demo::DEMO_IMAGE_URL)
        .unwrap()
        .clone();
    let open = |gui: &mut Gui| {
        let _ = gui.update(Message::OpenViewer(Box::new(picture.clone())));
        gui.viewer.as_ref().map(|v| v.step)
    };
    let chat = iced::Rectangle::new((100.0, 200.0).into(), (210.0, 140.0).into());
    assert_eq!(open(&mut gui), Some(Step::Asking));
    let _ = gui.view();
    let _ = gui.update(Message::ViewerFrom(Some(chat)));
    assert_eq!(gui.viewer.as_ref().map(|v| v.step), Some(Step::From(chat)));
    // Closing waits for the answer of the chat, then for the picture.
    let _ = gui.update(Message::CloseViewer);
    let _ = gui.update(Message::ViewerGone);
    assert!(gui.viewer.is_some(), "it has not left yet");
    let _ = gui.update(Message::ViewerBack(Some(chat)));
    assert_eq!(gui.viewer.as_ref().map(|v| v.step), Some(Step::Back(chat)));
    let _ = gui.view();
    let _ = gui.update(Message::ViewerGone);
    assert!(gui.viewer.is_none());

    // The chat has moved: at once, both ways.
    open(&mut gui);
    let _ = gui.update(Message::ViewerFrom(None));
    assert_eq!(gui.viewer.as_ref().map(|v| v.step), Some(Step::Open));
    let _ = gui.update(Message::CloseViewer);
    let _ = gui.update(Message::ViewerBack(None));
    assert!(gui.viewer.is_none());

    // Esc twice does not wait.
    open(&mut gui);
    let _ = gui.update(Message::ViewerFrom(Some(chat)));
    let _ = gui.update(Message::ViewerBack(Some(chat)));
    let _ = gui.update(Message::CloseViewer);
    assert!(gui.viewer.is_none());
}

#[test]
fn full_screen_view() {
    let mut gui = demo();
    let att = gui.store.messages["1001"]
        .iter()
        .flat_map(|m| m.attachments.iter())
        .find(|a| a.url == crate::demo::DEMO_IMAGE_URL)
        .unwrap()
        .clone();
    let _ = gui.update(Message::OpenViewer(Box::new(att)));
    assert!(matches!(
        gui.viewer.as_ref().map(|v| &v.image),
        Some(Preview::Ready(_))
    ));
    let _ = gui.view();
    // Nothing is downloaded in the demo.
    let _ = gui.update(Message::SaveAttachment);
    assert!(matches!(
        gui.viewer.as_ref().map(|v| &v.save),
        Some(SaveState::Idle)
    ));
    let _ = gui.update(Message::Noop);
    assert!(gui.viewer.is_some());
    let _ = gui.update(Message::CloseViewer);
    assert!(gui.viewer.is_none());

    // Real attachment: the download of the large version starts.
    let real: Attachment = serde_json::from_value(serde_json::json!({
        "id": "9", "filename": "foto.jpg", "size": 2048,
        "url": "https://cdn.discordapp.com/attachments/1/9/foto.jpg",
        "proxy_url": "https://media.discordapp.net/attachments/1/9/foto.jpg",
        "content_type": "image/jpeg", "width": 4000, "height": 3000
    }))
    .unwrap();
    let _ = gui.update(Message::OpenViewer(Box::new(real)));
    let v = gui.viewer.as_ref().unwrap();
    assert!(matches!(v.image, Preview::Loading));
    let url = v.url.clone().unwrap();
    assert!(url.ends_with("width=2560&height=1920"), "{url}");
    let _ = gui.view();
    let _ = gui.update(Message::ViewerLoaded {
        url,
        result: Err("test".into()),
    });
    assert!(matches!(gui.viewer.as_ref().unwrap().image, Preview::Failed));
    let _ = gui.update(Message::Saved(Err("disk full".into())));
    assert!(matches!(gui.viewer.as_ref().unwrap().save, SaveState::Failed(_)));

    // Any other file (here a video with a size) opens without downloading
    // anything: the viewer only offers the download.
    let video: Attachment = serde_json::from_value(serde_json::json!({
        "id": "10", "filename": "clip.mp4", "size": 4096,
        "url": "https://cdn.discordapp.com/attachments/1/10/clip.mp4",
        "proxy_url": "https://media.discordapp.net/attachments/1/10/clip.mp4",
        "content_type": "video/mp4", "width": 1280, "height": 720
    }))
    .unwrap();
    let _ = gui.update(Message::OpenViewer(Box::new(video)));
    let v = gui.viewer.as_ref().unwrap();
    assert!(v.url.is_none());
    assert!(matches!(v.image, Preview::Failed));
    let _ = gui.view();
    let _ = gui.view();
}

#[test]
fn gifs_decoded_at_the_screen_size() {
    let (w, h) = media::display_size(1000, 400);
    // At scale 1.19 a bit more than the logical size, never the double.
    let (dw, dh) = decode_size(1000, 400, 1.19);
    assert_eq!((dw, dh), ((w * 1.19).ceil() as u32, (h * 1.19).ceil() as u32));
    assert!(dw < (w * 2.0) as u32);
    // Never more than the original.
    assert_eq!(decode_size(100, 40, 3.0), (100, 40));
    // The window tells its scale; out-of-range values are clamped.
    let mut gui = demo();
    let _ = gui.update(Message::ScaleFactor(1.25));
    assert_eq!(gui.scale, 1.25);
    let _ = gui.update(Message::ScaleFactor(0.0));
    assert_eq!(gui.scale, 1.0);
}

#[test]
fn link_gifs_are_animated() {
    let gui = demo();
    // The demo GIF is generated locally and animated.
    match gui.previews.get(crate::demo::DEMO_GIF_URL) {
        Some(Preview::Animated(a)) => assert!(a.frames_in_memory() > 1),
        _ => panic!("demo GIF not animated"),
    }
    let _ = gui.view();
}

#[test]
fn real_gif_falling_back_to_the_static_image() {
    let mut gui = demo();
    let mut msg = crate::demo::local_message(
        "1001",
        None,
        "https://tenor.com/view/gatto-1",
        gui.store.messages.get("1001"),
    );
    msg.embeds = serde_json::from_value(serde_json::json!([{
        "type": "gifv", "url": "https://tenor.com/view/gatto-1", "provider": {"name": "Tenor"},
        "thumbnail": {"url": "https://media.tenor.com/abcAAAAe/gatto.png",
            "proxy_url": "https://images-ext-1.discordapp.net/external/s/https/media.tenor.com/abcAAAAe/gatto.png",
            "width": 498, "height": 280},
        "video": {"url": "https://media.tenor.com/abcAAAPo/gatto.mp4",
            "proxy_url": "https://images-ext-1.discordapp.net/external/v/https/media.tenor.com/abcAAAPo/gatto.mp4",
            "width": 498, "height": 280}
    }]))
    .unwrap();
    gui.store.insert_message(msg);
    let _ = gui.request_previews();
    // The clip from Discord's proxy first (never Tenor itself).
    let gif =
        "https://images-ext-1.discordapp.net/external/v/https/media.tenor.com/abcAAAPo/gatto.mp4".to_string();
    let still =
        "https://images-ext-1.discordapp.net/external/s/https/media.tenor.com/abcAAAAe/gatto.png".to_string();
    assert!(matches!(gui.previews.get(&gif), Some(Preview::Loading)));
    assert!(!gui.previews.contains_key(&still));
    let _ = gui.view();
    assert!(!gui
        .previews
        .keys()
        .any(|u| u.starts_with("https://media.tenor.com")));
    // If the clip does not arrive, Discord's static image is used.
    let _ = gui.update(Message::PreviewLoaded {
        url: gif,
        result: Err("404".into()),
    });
    assert!(matches!(gui.previews.get(&still), Some(Preview::Loading)));
    let _ = gui.view();
}

#[test]
fn emoji_picker() {
    let mut gui = demo();
    gui.composer = "hi ".into();
    let _ = gui.update(Message::TogglePicker(picker::Tab::Emoji));
    assert!(gui.picker.is_some());
    let _ = gui.view();
    let _ = gui.update(Message::EmojiQuery("crab".into()));
    let _ = gui.view();
    let _ = gui.update(Message::PickEmoji("🦀"));
    assert_eq!(gui.composer, "hi 🦀");
    assert!(gui.picker.is_none());
    assert_eq!(gui.recent_emojis, vec!["🦀"]);
    // Reopening starts from the recently used; the same button closes it.
    let _ = gui.update(Message::TogglePicker(picker::Tab::Emoji));
    assert_eq!(gui.picker.as_ref().unwrap().section, picker::Section::Recent);
    let _ = gui.view();
    let _ = gui.update(Message::TogglePicker(picker::Tab::Emoji));
    assert!(gui.picker.is_none());
}

#[test]
fn gif_picker() {
    let mut gui = demo();
    let before = gui.store.messages["1001"].len();
    // Previews are off until turned on (they come from Klipy): titles only.
    assert!(!gui.settings.gif_picker_previews);
    let _ = gui.update(Message::TogglePicker(picker::Tab::Gif));
    let p = gui.picker.as_ref().unwrap();
    assert!(!p.shown_gifs().is_empty());
    let _ = gui.view();
    // The line under the titles opens the settings on "Text & images".
    let _ = gui.update(Message::OpenGifSettings);
    assert!(gui.picker.is_none());
    assert_eq!(
        gui.settings_panel.as_ref().map(|p| p.section),
        Some(settings::Section::TextImages)
    );
    let _ = gui.view();
    let _ = gui.update(Message::Setting(settings::Change::GifPickerPreviews(true)));
    assert!(gui.settings.gif_picker_previews);
    let _ = gui.update(Message::CloseSettings);
    let _ = gui.update(Message::TogglePicker(picker::Tab::Gif));
    assert!(matches!(
        gui.previews.get(crate::demo::DEMO_GIF_URL),
        Some(Preview::Animated(_))
    ));
    let _ = gui.view();
    // An old search does not overwrite the new one.
    let _ = gui.update(Message::GifQuery("ferr".into()));
    let _ = gui.update(Message::GifQuery("ferris".into()));
    let _ = gui.update(Message::GifSearch(1));
    assert!(!gui.picker.as_ref().unwrap().searching);
    let _ = gui.update(Message::GifSearch(2));
    let url = gui.picker.as_ref().unwrap().shown_gifs()[0].url.clone();
    // Click on a GIF: the link is sent and the GIF shows up in the chat.
    gui.composer = "draft".into();
    let _ = gui.update(Message::PickGif(url.clone()));
    assert!(gui.picker.is_none());
    assert_eq!(gui.composer, "draft");
    let list = &gui.store.messages["1001"];
    assert_eq!(list.len(), before + 1);
    assert_eq!(list.last().unwrap().content, url);
    assert_eq!(list.last().unwrap().embeds.len(), 1);
    let _ = gui.view();
}

#[test]
fn server_emojis_only_in_their_server() {
    let mut gui = demo();
    // The emojis in the channel's messages already have their image.
    let ferris = media::emoji_url("123456789", false);
    assert!(matches!(gui.small_images.get(&ferris), Some(Preview::Ready(_))));
    // In the picker: those of the server, without the animated ones (no
    // Nitro) and without those reserved to a role.
    let _ = gui.update(Message::TogglePicker(picker::Tab::Emoji));
    assert_eq!(gui.picker.as_ref().unwrap().section, picker::Section::Server);
    let usable: Vec<_> = gui
        .store
        .usable_emojis("1001")
        .iter()
        .map(|e| e.name.clone())
        .collect();
    assert_eq!(usable, ["ferris", "cargo", "clippy"]);
    assert!(gui
        .small_images
        .contains_key(&media::emoji_url("123456790", false)));
    let _ = gui.view();
    let _ = gui.update(Message::PickServerEmoji("cargo".into()));
    assert_eq!(gui.composer, ":cargo:");
    gui.composer.push_str(" hi :ferris: :ferris_party:");
    let _ = gui.update(Message::Send);
    let last = gui.store.messages["1001"].last().unwrap();
    assert_eq!(
        last.content,
        "<:cargo:123456790> hi <:ferris:123456789> :ferris_party:"
    );
    let _ = gui.view();

    // In a direct message server emojis are not used.
    let _ = gui.update(Message::OpenChannel("5001".into()));
    assert!(gui.store.usable_emojis("5001").is_empty());
    gui.composer = ":ferris:".into();
    let _ = gui.update(Message::Send);
    assert_eq!(gui.store.messages["5001"].last().unwrap().content, ":ferris:");
    let _ = gui.update(Message::TogglePicker(picker::Tab::Emoji));
    assert_ne!(gui.picker.as_ref().unwrap().section, picker::Section::Server);
    let _ = gui.view();
}

#[test]
fn email_and_password_login_answers() {
    let mut gui = Gui::blank();
    let _ = gui.update(Message::LoginTab(LoginTab::Password));
    let _ = gui.view();
    // Nothing written: nothing sent.
    let _ = gui.update(Message::SubmitPassword);
    assert!(!gui.login.busy && gui.login.error.is_some());
    let _ = gui.update(Message::EmailInput("me@example.com".into()));
    let _ = gui.update(Message::PasswordInput("secret".into()));
    assert!(gui.login.error.is_none());

    // Two-factor code asked: the password is dropped, the ticket kept.
    let two_factor = || Ok(Answer::TwoFactor(TwoFactor::for_tests(true)));
    let _ = gui.update(Message::PasswordAnswer(two_factor()));
    assert!(gui.login.password.is_empty() && gui.login.two_factor.is_some());
    let _ = gui.view();
    let _ = gui.update(Message::CodeInput("123 456 789 012 345".into()));
    assert_eq!(gui.login.code.chars().count(), 12);
    let _ = gui.update(Message::PasswordAnswer(Ok(Answer::Refused("no".into()))));
    assert!(gui.login.two_factor.is_some() && gui.login.code.is_empty());

    // New location: back to the form, with the email kept, to sign in again.
    let _ = gui.update(Message::PasswordAnswer(Ok(Answer::NewLocation)));
    assert!(gui.login.two_factor.is_none());
    assert_eq!(gui.login.email, "me@example.com");
    assert_eq!(
        gui.login.notice.as_deref(),
        Some(password_login::new_location_notice())
    );
    let _ = gui.view();

    // Only SMS or a security key: not handled, said so.
    let _ = gui.update(Message::PasswordInput("secret".into()));
    let _ = gui.update(Message::PasswordAnswer(Ok(Answer::TwoFactor(
        TwoFactor::for_tests(false),
    ))));
    assert!(gui.login.two_factor.is_none() && gui.login.error.is_some());
    assert!(gui.login.password.is_empty());

    // No answer from Discord: the fields stay, to try again.
    let _ = gui.update(Message::PasswordInput("secret".into()));
    let _ = gui.update(Message::PasswordAnswer(Err("offline".into())));
    assert_eq!(gui.login.password, "secret");
    let _ = gui.update(Message::PasswordAnswer(Ok(Answer::Captcha)));
    assert_eq!(gui.login.error.as_deref(), Some(password_login::captcha_notice()));
    assert_eq!(gui.screen, Screen::Login);
}

#[test]
fn our_stream_in_the_demo() {
    let mut gui = demo();
    // Not in a call: nothing opens.
    let _ = gui.update(Message::OpenGoLive);
    assert!(gui.golive_picker.is_none());
    let _ = gui.update(Message::JoinVoice("1021".into()));
    let _ = gui.update(Message::Voice(VoiceEvent::Connected {
        mode: "aead_aes256_gcm_rtpsize",
    }));
    let _ = gui.view();
    let _ = gui.update(Message::OpenGoLive);
    assert!(gui.golive_picker.is_some());
    let _ = gui.view();
    // The list arrives (here, as the task would give it): the test picture first.
    let _ = gui.update(Message::GoLiveSources(golive::sources(true)));
    let picker = gui.golive_picker.as_ref().unwrap();
    assert_eq!(
        picker.source().unwrap().kind,
        crate::capture::SourceKind::TestPattern
    );
    let _ = gui.update(Message::GoLiveQuality(crate::video::encoder::Quality::Sd30));
    let _ = gui.update(Message::GoLiveSound(false));
    assert!(!gui.settings.golive_sound);
    let _ = gui.view();
    let _ = gui.update(Message::StartGoLive);
    assert!(gui.golive_picker.is_none());
    let g = gui.golive.as_ref().expect("stream not started");
    assert!(g.demo && g.running.sound.is_none());
    assert_eq!(g.quality, crate::video::encoder::Quality::Sd30);
    // Our LIVE badge next to us, and "Live" in the call panel.
    let me = gui.store.me_id().unwrap().to_string();
    assert!(gui.store.streaming.contains(&me));
    let _ = gui.update(Message::GoLiveVoice(VoiceEvent::Connected {
        mode: "aead_aes256_gcm_rtpsize",
    }));
    assert_eq!(gui.golive.as_ref().unwrap().status, golive::Status::Connected);
    let _ = gui.view();
    // Stop: the capture is dropped, the badge goes away.
    let _ = gui.update(Message::StopGoLive);
    assert!(gui.golive.is_none());
    assert!(!gui.store.streaming.contains(&me));
    // Leaving the call also ends a stream.
    let _ = gui.update(Message::OpenGoLive);
    let _ = gui.update(Message::GoLiveSources(golive::sources(true)));
    let _ = gui.update(Message::StartGoLive);
    assert!(gui.golive.is_some());
    let _ = gui.update(Message::LeaveVoice);
    assert!(gui.golive.is_none());
}

#[test]
fn voice_chat_in_the_demo() {
    let mut gui = demo();
    // Giulia and Marco are already in the demo voice channel.
    assert_eq!(gui.store.voice_members("1021").len(), 2);
    let _ = gui.update(Message::JoinVoice("1021".into()));
    let v = gui.voice.as_ref().expect("voice not started");
    assert!(v.demo);
    assert_eq!(v.status, voice::Status::Connecting);
    let _ = gui.view();
    // Connection events (in the demo they come from the fake server).
    let _ = gui.update(Message::Voice(VoiceEvent::Connected {
        mode: "aead_aes256_gcm_rtpsize",
    }));
    let _ = gui.update(Message::Voice(VoiceEvent::Speaking {
        user_id: "901".into(),
        speaking: true,
    }));
    assert_eq!(gui.store.voice_members("1021").len(), 3);
    assert!(gui.voice.as_ref().unwrap().speaking.contains("901"));
    let _ = gui.view();
    let _ = gui.update(Message::LeaveVoice);
    assert!(gui.voice.is_none());
    assert_eq!(gui.store.voice_members("1021").len(), 2);

    // A final error stays visible until leaving.
    let _ = gui.update(Message::JoinVoice("1021".into()));
    let _ = gui.update(Message::Voice(VoiceEvent::Closed(Some("test".into()))));
    assert_eq!(
        gui.voice.as_ref().unwrap().status,
        voice::Status::Failed("test".into())
    );
    let _ = gui.view();
    // In the same channel again: try again.
    let _ = gui.update(Message::JoinVoice("1021".into()));
    assert_eq!(gui.voice.as_ref().unwrap().status, voice::Status::Connecting);
}

#[test]
fn switching_voice_channel_survives_the_late_leave_update() {
    let mut gui = demo();
    gui.demo = false;
    let (link, mut commands) = crate::discord::gateway::commands();
    gui.gateway_link = Some(link);
    gui.store.upsert_channel(
        serde_json::from_value(serde_json::json!({
            "id": "1022", "type": 2, "name": "Second room", "guild_id": "100", "parent_id": "1020"
        }))
        .unwrap(),
    );
    let me = gui.store.me_id().unwrap().to_string();
    let state = |channel: Option<&str>| {
        let v: VoiceState = serde_json::from_value(serde_json::json!({
            "guild_id": "100", "channel_id": channel, "user_id": me, "session_id": "s1"
        }))
        .unwrap();
        Message::Gateway(GatewayEvent::VoiceState(v))
    };

    let _ = gui.update(Message::JoinVoice("1021".into()));
    let _ = gui.update(state(Some("1021")));
    assert!(gui.voice.as_ref().unwrap().confirmed);
    // Switch: only "join 1022" goes to Discord, no "leave".
    while commands.try_recv().is_ok() {}
    let _ = gui.update(Message::JoinVoice("1022".into()));
    let sent: Vec<_> = std::iter::from_fn(|| commands.try_recv().ok()).collect();
    assert_eq!(sent.len(), 1);
    assert!(format!("{:?}", sent[0]).contains("1022"));
    // A late "left" for the old channel does not close the new connection.
    let _ = gui.update(state(None));
    assert_eq!(gui.voice.as_ref().unwrap().channel_id, "1022");
    let _ = gui.update(state(Some("1022")));
    assert_eq!(gui.voice.as_ref().unwrap().session_id.as_deref(), Some("s1"));
    // Once confirmed, leaving for real closes it.
    let _ = gui.update(state(None));
    assert!(gui.voice.is_none());

    // Asking again for the channel Discord already has us in: the
    // session id is reused, since Discord does not send it again.
    let _ = gui.update(state(Some("1021")));
    let _ = gui.update(Message::JoinVoice("1021".into()));
    assert_eq!(gui.voice.as_ref().unwrap().session_id.as_deref(), Some("s1"));
}

#[test]
fn avatars_icons_and_profiles_in_the_demo() {
    let mut gui = demo();
    // Server icon and avatars are made locally in the demo, no downloads.
    let icon = media::guild_icon_url("100", gui.store.guild("100").and_then(|g| g.icon()), ICON_PX).unwrap();
    assert!(matches!(gui.small_images.get(&icon), Some(Preview::Ready(_))));
    let giulia = gui.store.avatar_url(Some("100"), "901", AVATAR_PX).unwrap();
    assert!(matches!(gui.small_images.get(&giulia), Some(Preview::Ready(_))));
    assert_eq!(gui.small_downloads, 0);
    // Server nickname instead of the account name.
    let marco = gui.store.users["902"].clone();
    assert_eq!(gui.store.name_in(Some("100"), &marco), "Marco (ops)");

    // Click on Giulia in the server: the server profile with her roles.
    let _ = gui.update(Message::OpenProfile {
        user_id: "901".into(),
        guild_id: Some("100".into()),
    });
    let p = gui.profile.as_ref().expect("profile not open");
    assert_eq!(p.tab, profile::Tab::Server);
    let profile::Data::Ready(data) = &p.data else {
        panic!("demo profile not ready")
    };
    assert_eq!(data.guild_member.as_ref().unwrap().roles, vec!["5", "7"]);
    let _ = gui.view();
    let _ = gui.update(Message::ProfileTab(profile::Tab::Account));
    let _ = gui.view();
    let _ = gui.update(Message::CloseProfile);
    assert!(gui.profile.is_none());

    // Unknown user: an error in the card, not a crash.
    let _ = gui.update(Message::OpenProfile {
        user_id: "123".into(),
        guild_id: None,
    });
    assert!(matches!(
        gui.profile.as_ref().unwrap().data,
        profile::Data::Failed(_)
    ));
    let _ = gui.view();
    let _ = gui.update(Message::CloseProfile);

    // Direct messages: Giulia's avatar next to her conversation; the
    // group without a picture shows the initials.
    let _ = gui.update(Message::SelectGuild(None));
    let dm = gui.store.dms.iter().find(|c| c.id == "5001").unwrap().clone();
    let (colour, url) = gui.store.dm_picture(&dm, AVATAR_PX);
    assert_eq!(colour, "901");
    assert!(matches!(
        gui.small_images.get(&url.unwrap()),
        Some(Preview::Ready(_))
    ));
    let group = gui.store.dms.iter().find(|c| c.id == "5002").unwrap().clone();
    assert_eq!(
        gui.store.dm_picture(&group, AVATAR_PX),
        ("5002".to_string(), None)
    );
    let _ = gui.view();
}

#[test]
fn microphone_starts_off_and_follows_the_connection() {
    let mut gui = demo();
    let _ = gui.update(Message::JoinVoice("1021".into()));
    let _ = gui.update(Message::Voice(VoiceEvent::Connected {
        mode: "aead_aes256_gcm_rtpsize",
    }));
    let v = gui.voice.as_ref().unwrap();
    assert!(!v.mic_on && !v.deafened);
    assert_eq!(v.encryption, voice_net::Encryption::Pending);
    // Alone in the channel: shown as such, not as a setup that hangs.
    let _ = gui.update(Message::Voice(VoiceEvent::Encryption(
        voice_net::Encryption::Alone,
    )));
    assert_eq!(
        gui.voice.as_ref().unwrap().encryption,
        voice_net::Encryption::Alone
    );
    let _ = gui.view();
    let _ = gui.update(Message::Voice(VoiceEvent::Encryption(
        voice_net::Encryption::Active {
            privacy_code: "123451234512345123451234512345".into(),
        },
    )));
    // The state shown is the one confirmed by the connection.
    let _ = gui.update(Message::Voice(VoiceEvent::Microphone(true)));
    assert!(gui.voice.as_ref().unwrap().mic_on);
    let _ = gui.view();
    let _ = gui.update(Message::ToggleDeafen);
    assert!(gui.voice.as_ref().unwrap().deafened);
    let _ = gui.update(Message::Voice(VoiceEvent::Microphone(false)));
    assert!(!gui.voice.as_ref().unwrap().mic_on);
    let _ = gui.update(Message::Voice(VoiceEvent::Closed(Some("test".into()))));
    assert!(!gui.voice.as_ref().unwrap().mic_on);
}

#[test]
fn preview_cache_is_bounded() {
    let mut gui = demo();
    for i in 0..(MAX_PREVIEWS + 20) {
        gui.remember_preview(format!("u{i}"), Preview::Failed);
    }
    assert_eq!(gui.previews.len(), MAX_PREVIEWS);
    assert!(!gui.previews.contains_key("u0"));
    assert!(gui.previews.contains_key(&format!("u{}", MAX_PREVIEWS + 19)));
}

#[test]
fn readable_sizes() {
    assert_eq!(human_size(245_760), "240 KB");
    assert_eq!(human_size(512), "512 B");
    assert_eq!(human_size(0), "");
}

#[test]
fn a_too_slow_dpdfnet_is_told_with_a_notice() {
    use crate::audio::process::Noise;
    let mut gui = demo();
    gui.settings.audio.noise_suppression = Noise::DpdfNet;
    let _ = gui.update(Message::JoinVoice("1021".into()));
    let _ = gui.update(Message::Voice(VoiceEvent::Connected {
        mode: "aead_aes256_gcm_rtpsize",
    }));
    let _ = gui.update(Message::Voice(VoiceEvent::NoiseTooSlow));
    assert!(gui.noise_notice && gui.popup_open());
    assert!(
        gui.voice.as_ref().unwrap().audio_error.is_some(),
        "also in the voice panel"
    );
    let _ = gui.view();
    // OK: closed, nothing changed.
    let _ = gui.update(Message::NoiseNotice(None));
    assert!(!gui.noise_notice);
    assert_eq!(gui.settings.audio.noise_suppression, Noise::DpdfNet);
    assert!(!gui.settings.audio.keep_noise_model);
    // "Always keep DPDFNet": the switch turns on, the model stays.
    let _ = gui.update(Message::Voice(VoiceEvent::NoiseTooSlow));
    let _ = gui.update(Message::NoiseNotice(Some(settings::Change::KeepNoiseModel(true))));
    assert!(!gui.noise_notice);
    assert!(gui.settings.audio.keep_noise_model);
    assert!(gui.settings.audio.processing().keep_model);
    assert!(gui.voice.as_ref().unwrap().audio_error.is_none());
    // "Use RNNoise from now on".
    let _ = gui.update(Message::Voice(VoiceEvent::NoiseTooSlow));
    let _ = gui.update(Message::NoiseNotice(Some(settings::Change::NoiseSuppression(
        Noise::RnNoise,
    ))));
    assert_eq!(gui.settings.audio.noise_suppression, Noise::RnNoise);
    // The switch only means something for DPDFNet.
    assert!(!gui.settings.audio.processing().keep_model);
}

#[test]
fn cards_and_spoilers_in_the_demo() {
    let mut gui = demo();
    let _ = gui.update(Message::OpenChannel(crate::demo::UNREAD_CHANNEL.into()));
    let _ = gui.view();
    let list = &gui.store.messages[crate::demo::UNREAD_CHANNEL];
    let card = list.iter().find(|m| m.id == "61002").unwrap();
    let c = media::embed_card(&card.embeds[0]).unwrap();
    assert_eq!(c.fields.len(), 4);
    assert_eq!(c.color, Some(0x57_F2_87));
    let page = list.iter().find(|m| m.id == "61003").unwrap();
    let thumb = media::embed_card(&page.embeds[0]).unwrap().thumbnail.unwrap();
    // A link's picture opens full screen like an attachment (in the demo
    // it is made here, nothing is downloaded, not even when saving).
    let a = media::link_image(&thumb.url, thumb.width, thumb.height);
    assert!(a.is_image());
    let _ = gui.update(Message::OpenViewer(Box::new(a)));
    assert!(matches!(
        gui.viewer.as_ref().map(|v| &v.image),
        Some(Preview::Ready(_))
    ));
    let _ = gui.view();
    let _ = gui.update(Message::SaveAttachment);
    assert!(matches!(
        gui.viewer.as_ref().map(|v| &v.save),
        Some(SaveState::Idle)
    ));
    let _ = gui.update(Message::CloseViewer);
    // The spoilers: hidden until clicked, then shown (and kept).
    let key = chat::Spoilers::new("61004", "t", &gui.revealed).key(0);
    assert!(chat::Spoilers::new("61004", "t", &gui.revealed).hidden(0));
    let _ = gui.update(Message::RevealSpoiler(key));
    assert!(!chat::Spoilers::new("61004", "t", &gui.revealed).hidden(0));
    let picture = chat::Spoilers::new("61004", "a2", &gui.revealed).key(0);
    let _ = gui.update(Message::RevealSpoiler(picture));
    let _ = gui.view();
    // Bounded.
    for i in 0..MAX_REVEALED + 5 {
        let _ = gui.update(Message::RevealSpoiler(format!("x:t:{i}")));
    }
    assert!(gui.revealed.len() <= MAX_REVEALED);
}

#[test]
fn links_are_opened_only_after_asking() {
    let mut gui = demo();
    let _ = gui.update(Message::OpenChannel(crate::demo::UNREAD_CHANNEL.into()));
    // A page's preview: the click asks first, showing the site.
    let _ = gui.update(Message::OpenLink(
        "https://blog.example.org/async-gateways".into(),
    ));
    let link = gui.link_prompt.clone().unwrap();
    assert_eq!(link.host, "blog.example.org");
    assert!(gui.popup_open());
    let _ = gui.view();
    // Cancel: nothing opened.
    let _ = gui.update(Message::ConfirmLink(false));
    assert!(gui.link_prompt.is_none());
    // A local address or another scheme is not even asked.
    for bad in [
        "http://127.0.0.1:8080/",
        "file:///etc/passwd",
        "javascript:alert(1)",
    ] {
        let _ = gui.update(Message::OpenLink(bad.into()));
        assert!(gui.link_prompt.is_none(), "{bad}");
    }
    // In the demo "Open" opens nothing (no outside connection).
    let _ = gui.update(Message::OpenLink("https://example.com/".into()));
    let _ = gui.update(Message::ConfirmLink(true));
    assert!(gui.link_prompt.is_none());
}

#[test]
fn tagging_people_and_roles_with_at() {
    let mut gui = demo();
    let _ = gui.update(Message::OpenChannel("1001".into()));
    // `@` alone opens the list; the start of a name narrows it.
    let _ = gui.update(Message::ComposerChanged("@".into()));
    assert!(gui.mention.as_ref().is_some_and(|p| !p.items.is_empty()));
    let _ = gui.update(Message::ComposerChanged("hi @mar".into()));
    let _ = gui.view();
    let p = gui.mention.as_ref().unwrap();
    assert_eq!(p.items[0].name, "Marco (ops)");
    // Enter chooses (it does not send): the box shows the name.
    let _ = gui.update(Message::Send);
    assert_eq!(gui.composer, "hi @Marco (ops) ");
    assert!(gui.mention.is_none());
    // A role, chosen with the arrows and Tab.
    let _ = gui.update(Message::ComposerChanged("hi @Marco (ops) and @c".into()));
    let n = gui.mention.as_ref().unwrap().items.len();
    let role = gui
        .mention
        .as_ref()
        .unwrap()
        .items
        .iter()
        .position(|c| c.token() == "<@&6>")
        .unwrap();
    for _ in 0..role {
        let _ = gui.update(Message::MentionMove(1));
    }
    let _ = gui.update(Message::MentionMove(n as i32)); // goes round
    let _ = gui.update(Message::MentionChooseSelected);
    assert_eq!(gui.composer, "hi @Marco (ops) and @Contributor ");
    // Sent with Discord's tags.
    let _ = gui.update(Message::Send);
    let last = gui.store.messages["1001"].last().unwrap();
    assert_eq!(last.content, "hi <@902> and <@&6>");
    assert!(gui.composer.is_empty());
    // Esc closes the list; a name typed by hand stays text.
    let _ = gui.update(Message::ComposerChanged("@Marco".into()));
    let _ = gui.update(Message::MentionClose);
    assert!(gui.mention.is_none());
    let _ = gui.update(Message::ComposerChanged("@Marco (ops) ".into()));
    let _ = gui.update(Message::Send);
    assert_eq!(gui.store.messages["1001"].last().unwrap().content, "@Marco (ops)");
}

#[test]
fn message_box_takes_several_lines() {
    use iced::widget::text_editor::{Action, Edit};
    let mut gui = demo();
    let _ = gui.update(Message::OpenChannel("1001".into()));
    let type_text = |gui: &mut Gui, s: &str| {
        for c in s.chars() {
            let edit = if c == '\n' { Edit::Enter } else { Edit::Insert(c) };
            let _ = gui.update(Message::ComposerAction(Action::Edit(edit)));
        }
    };
    // Shift+Enter (Edit::Enter in the box) starts a new line.
    type_text(&mut gui, "first line\nsecond");
    assert_eq!(gui.composer, "first line\nsecond");
    let _ = gui.view();
    // Enter sends the whole text, lines included.
    let _ = gui.update(Message::Send);
    assert_eq!(
        gui.store.messages["1001"].last().unwrap().content,
        "first line\nsecond"
    );
    assert!(gui.composer.is_empty());
    assert_eq!(gui.composer_editor.text(), "");
    // A name chosen in the `@` list reaches the box, cursor at the end.
    type_text(&mut gui, "hi @mar");
    assert!(gui.mention.is_some());
    let _ = gui.update(Message::Send);
    assert_eq!(gui.composer, "hi @Marco (ops) ");
    assert_eq!(gui.composer_editor.text(), "hi @Marco (ops) ");
    type_text(&mut gui, "!");
    assert_eq!(gui.composer, "hi @Marco (ops) !");
    // Moving the cursor changes nothing.
    let _ = gui.update(Message::ComposerAction(Action::Move(
        iced::widget::text_editor::Motion::Home,
    )));
    assert_eq!(gui.composer, "hi @Marco (ops) !");
}

#[test]
fn message_box_keys() {
    use iced::keyboard::{key, Key, Modifiers};
    use iced::widget::text_editor::{Binding, KeyPress, Status};
    let press = |named: key::Named, modifiers: Modifiers| KeyPress {
        key: Key::Named(named),
        modified_key: Key::Named(named),
        physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
        modifiers,
        text: None,
        status: Status::Focused { is_hovered: false },
    };
    let keys = compose::key_binding(false, None);
    assert!(matches!(
        keys(press(key::Named::Enter, Modifiers::empty())),
        Some(Binding::Custom(Message::Send))
    ));
    assert!(matches!(
        keys(press(key::Named::Enter, Modifiers::SHIFT)),
        Some(Binding::Enter)
    ));
    assert!(keys(press(key::Named::Escape, Modifiers::empty())).is_none());
    assert!(matches!(
        keys(press(key::Named::ArrowUp, Modifiers::empty())),
        Some(Binding::Move(_))
    ));
    // In an empty box, with a message of ours to edit.
    let keys_mine = compose::key_binding(false, Some("1".into()));
    assert!(matches!(
        keys_mine(press(key::Named::ArrowUp, Modifiers::empty())),
        Some(Binding::Custom(Message::StartEdit(id))) if id == "1"
    ));
    assert!(matches!(
        keys_mine(press(key::Named::ArrowUp, Modifiers::SHIFT)),
        Some(Binding::Select(_))
    ));
    // With the `@` list open the arrows and Tab belong to the list.
    let keys = compose::key_binding(true, Some("1".into()));
    assert!(keys(press(key::Named::ArrowUp, Modifiers::empty())).is_none());
    assert!(keys(press(key::Named::Tab, Modifiers::empty())).is_none());
    assert!(matches!(
        keys(press(key::Named::Enter, Modifiers::empty())),
        Some(Binding::Custom(Message::Send))
    ));
}

#[test]
fn the_call_view_opens_with_the_channel_and_closes_with_the_chat() {
    let mut gui = demo();
    assert!(!gui.call_shown());
    // Joining a voice channel opens its call, over the chat.
    let _ = gui.update(Message::JoinVoice("1021".into()));
    assert!(gui.call_shown());
    let _ = gui.view();
    // 902 has the webcam on: the demo gives them a moving picture.
    let v = gui.voice.as_ref().unwrap();
    assert!(gui.store.voice_status.get("902").is_some_and(|f| f.video));
    assert_eq!(v.cameras.users(), ["902"]);
    // Back to the chat, and back to the call (the channel or the panel).
    let _ = gui.update(Message::CloseCall);
    assert!(!gui.call_shown());
    let _ = gui.update(Message::OpenCall);
    assert!(gui.call_shown());
    let _ = gui.update(Message::OpenChannel("1001".into()));
    assert!(!gui.call_shown());
    // Watching a stream shows the call; stopping stays in it.
    let _ = gui.update(Message::WatchStreamOf(stream::StreamRef {
        guild_id: Some("100".into()),
        channel_id: "1021".into(),
        user_id: "901".into(),
    }));
    assert!(gui.call_shown());
    let _ = gui.view();
    let _ = gui.update(Message::StopWatching);
    assert!(gui.call_shown());
    let _ = gui.view();
    // Nobody streaming: the people as big tiles.
    gui.store.streaming.clear();
    let _ = gui.view();
    // Leaving the channel closes it.
    let _ = gui.update(Message::LeaveVoice);
    assert!(!gui.call_shown());
    let _ = gui.update(Message::OpenCall);
    assert!(!gui.call_shown());
}

#[test]
fn a_stream_we_cannot_watch_does_not_open_the_call() {
    let mut gui = demo();
    let _ = gui.update(Message::JoinVoice("1021".into()));
    let _ = gui.update(Message::CloseCall);
    assert!(!gui.call_shown());
    // The meeting room is locked for us: refused, and the chat stays.
    assert!(!gui.store.can_connect("1023"));
    let _ = gui.update(Message::WatchStreamOf(stream::StreamRef {
        guild_id: Some("100".into()),
        channel_id: "1023".into(),
        user_id: "903".into(),
    }));
    assert!(gui.watching.is_empty());
    assert!(!gui.call_shown());
    assert!(gui.status.as_ref().is_some_and(|(_, error)| *error));
}

#[test]
fn pinned_messages_in_the_demo() {
    let mut gui = demo();
    let _ = gui.update(Message::OpenChannel("1001".into()));
    let _ = gui.update(Message::TogglePins);
    assert_eq!(gui.panel_shown(), Some(Panel::Pins));
    assert_eq!(gui.pins.rows.len(), 3);
    assert!(gui.popup_open());
    let _ = gui.view();

    // A pin among the loaded messages: the list stays.
    let _ = gui.update(Message::OpenPin("60003".into()));
    assert!(gui.panel_shown().is_none());
    assert_eq!(gui.highlight.as_deref(), Some("60003"));
    assert!(!gui.store.is_detached("1001"));

    // An old one: the messages around it, and a way back.
    let old = crate::demo::OLD_PIN;
    let _ = gui.update(Message::OpenPin(old.into()));
    assert!(gui.store.is_detached("1001"));
    assert_eq!(gui.highlight.as_deref(), Some(old));
    assert!(gui.store.find_message("1001", old).is_some());
    assert!(gui.store.find_message("1001", "60003").is_none());
    let _ = gui.view();
    let _ = gui.update(Message::BackToLatest);
    assert!(!gui.store.is_detached("1001"));
    assert!(gui.store.find_message("1001", "60003").is_some());

    // Writing from there goes back to the latest messages first.
    let _ = gui.update(Message::OpenPin(old.into()));
    let _ = gui.update(Message::ComposerChanged("Hello".into()));
    let _ = gui.update(Message::Send);
    assert!(!gui.store.is_detached("1001"));
    let list = &gui.store.messages["1001"];
    assert_eq!(list.last().unwrap().content, "Hello");
    assert!(list.iter().any(|m| m.id == "60003"));

    // A deleted message leaves the panel; another channel closes it.
    let _ = gui.update(Message::TogglePins);
    gui.pins.forget("60003");
    assert_eq!(gui.pins.rows.len(), 2);
    let _ = gui.update(Message::OpenChannel("1003".into()));
    assert!(gui.panel_shown().is_none());
    let _ = gui.update(Message::TogglePins);
    assert!(gui.pins.rows.is_empty() && gui.panel_shown() == Some(Panel::Pins));
    let _ = gui.view();
}

#[test]
fn one_panel_at_a_time() {
    let mut gui = demo();
    let _ = gui.update(Message::OpenChannel("1001".into()));
    for (toggle, panel) in [
        (Message::TogglePins, Panel::Pins),
        (Message::ToggleSearch, Panel::Search),
        (Message::ToggleThreads, Panel::Threads),
        (Message::TogglePins, Panel::Pins),
    ] {
        let _ = gui.update(toggle);
        assert_eq!(gui.panel_shown(), Some(panel));
        let _ = gui.view();
    }
    // Its own button closes it, and so does Esc.
    let _ = gui.update(Message::TogglePins);
    assert!(gui.panel_shown().is_none());
    let _ = gui.update(Message::ToggleThreads);
    let _ = gui.update(Message::ClosePanel);
    assert!(gui.panel_shown().is_none() && !gui.popup_open());
}

#[test]
fn no_pins_without_the_permission() {
    let mut gui = demo();
    // Hidden from us: neither the panel nor the request.
    gui.store.current = Some("1005".into());
    let _ = gui.update(Message::TogglePins);
    assert!(gui.panel.is_none() && gui.panel_shown().is_none());
}

#[test]
fn late_pages_do_not_mix_with_another_list() {
    let mut gui = demo();
    let _ = gui.update(Message::OpenChannel("1001".into()));
    let epoch = gui.store.history_epoch("1001");
    let _ = gui.update(Message::OpenPin(crate::demo::OLD_PIN.into()));
    let shown = gui.store.messages["1001"].len();
    // A page asked before the jump.
    let late = crate::demo::local_message("1001", None, "late", None);
    let _ = gui.update(Message::History {
        channel_id: "1001".into(),
        older: true,
        epoch,
        result: Ok(vec![late]),
    });
    assert_eq!(gui.store.messages["1001"].len(), shown);
    // Answers of a pins request that is no longer the last one.
    let _ = gui.update(Message::TogglePins);
    let rows = gui.pins.rows.len();
    let _ = gui.update(Message::PinsLoaded {
        request: gui.pins.request() + 1,
        result: Err("late".into()),
    });
    assert_eq!(gui.pins.rows.len(), rows);
}

#[test]
fn search_in_the_demo() {
    let mut gui = demo();
    let _ = gui.update(Message::OpenChannel("1001".into()));
    let _ = gui.update(Message::ToggleSearch);
    assert!(gui.panel_shown() == Some(Panel::Search) && gui.popup_open());
    // Typing asks nothing; Enter searches the whole server.
    let _ = gui.update(Message::SearchInput("GATEWAY".into()));
    assert!(gui.search.rows.is_empty());
    let _ = gui.update(Message::SearchSubmit);
    assert!(gui.search.rows.iter().all(|r| r.channel_id == "1003"));
    assert!(gui.search.rows.iter().any(|r| r.message_id == "61001"));
    let _ = gui.view();
    // Only this channel: nothing here.
    let _ = gui.update(Message::SearchOnlyChannel(true));
    assert!(gui.search.rows.is_empty());
    let _ = gui.view();
    let _ = gui.update(Message::SearchOnlyChannel(false));

    // A result in another channel opens it.
    let _ = gui.update(Message::OpenResult {
        channel_id: "1003".into(),
        message_id: "61001".into(),
    });
    assert!(gui.panel_shown().is_none());
    assert_eq!(gui.store.current.as_deref(), Some("1003"));
    assert_eq!(gui.highlight.as_deref(), Some("61001"));
    // Opened again, the results are still there; a deleted one goes away.
    let _ = gui.update(Message::ToggleSearch);
    let n = gui.search.rows.len();
    assert!(n > 0);
    gui.search.forget("61001");
    assert_eq!(gui.search.rows.len(), n - 1);

    // An old message, far from the loaded ones.
    let _ = gui.update(Message::SearchInput("channel rules".into()));
    let _ = gui.update(Message::SearchSubmit);
    assert_eq!(gui.search.rows.len(), 1);
    let _ = gui.update(Message::OpenResult {
        channel_id: "1001".into(),
        message_id: crate::demo::OLD_PIN.into(),
    });
    assert!(gui.store.is_detached("1001"));

    // Another place: the search starts empty.
    let _ = gui.update(Message::OpenChannel("5001".into()));
    let _ = gui.update(Message::ToggleSearch);
    assert!(gui.search.rows.is_empty());
    let _ = gui.view();
}

#[test]
fn search_results_are_checked() {
    let mut gui = demo();
    let _ = gui.update(Message::OpenChannel("1001".into()));
    let _ = gui.update(Message::ToggleSearch);
    let _ = gui.update(Message::SearchHas(rest::Has::Image));
    let page = |ids: &[(&str, &str)], total: u64| {
        let messages = ids
            .iter()
            .map(|(id, c)| {
                let mut m = crate::demo::local_message(c, None, "x", None);
                m.id = (*id).to_string();
                m
            })
            .collect();
        Ok(Box::new(crate::discord::models::SearchPage {
            messages,
            total_results: total,
            ..Default::default()
        }))
    };
    let _ = gui.update(Message::SearchInput("nothing at all".into()));
    let _ = gui.update(Message::SearchSubmit);
    assert!(gui.search.rows.is_empty());
    // A hidden channel, another server's, an unknown one: not shown.
    let _ = gui.update(Message::SearchLoaded {
        request: gui.search.request(),
        result: page(&[("9", "1001"), ("8", "1005"), ("7", "2001"), ("6", "4242")], 4),
    });
    let ids = |g: &Gui| -> Vec<String> { g.search.rows.iter().map(|r| r.message_id.clone()).collect() };
    assert_eq!(ids(&gui), ["9"]);
    // An answer to an older search is ignored.
    let _ = gui.update(Message::SearchLoaded {
        request: gui.search.request() - 1,
        result: page(&[("5", "1001")], 1),
    });
    assert_eq!(ids(&gui), ["9"]);
    // Nor can a result open a channel we cannot see.
    let _ = gui.update(Message::OpenResult {
        channel_id: "1005".into(),
        message_id: "8".into(),
    });
    assert_eq!(gui.store.current.as_deref(), Some("1001"));
    // Where we cannot read there is no search.
    let _ = gui.update(Message::ClosePanel);
    gui.store.current = Some("1005".into());
    let _ = gui.update(Message::ToggleSearch);
    assert!(gui.panel_shown().is_none());
}

/// Without a window or a graphics card.
pub(super) fn software_renderer() -> iced::Renderer {
    use iced::advanced::renderer::Headless;
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(<iced::Renderer as Headless>::new(
            iced::Font::DEFAULT,
            16.0.into(),
            Some("tiny-skia"),
        ))
        .expect("software renderer")
}

/// What a click at `at` sends, in a window of 1180 × 700.
fn click(gui: &Gui, at: (f32, f32)) -> Vec<Message> {
    use iced::advanced::{clipboard, layout, widget::Tree, Layout, Shell};
    use iced::{mouse, Event, Rectangle, Size};
    let window = Rectangle::with_size(Size::new(1180.0, 700.0));
    let renderer = software_renderer();
    let mut view = gui.view();
    let mut tree = Tree::new(&view);
    let limits = layout::Limits::new(Size::ZERO, window.size());
    let node = view.as_widget_mut().layout(&mut tree, &renderer, &limits);
    let mut messages = Vec::new();
    for event in [
        mouse::Event::ButtonPressed(mouse::Button::Left),
        mouse::Event::ButtonReleased(mouse::Button::Left),
    ] {
        view.as_widget_mut().update(
            &mut tree,
            &Event::Mouse(event),
            Layout::new(&node),
            mouse::Cursor::Available(at.into()),
            &renderer,
            &mut clipboard::Null,
            &mut Shell::new(&mut messages),
            &window,
        );
    }
    messages
}

#[test]
fn from_a_panel_to_another_with_one_click() {
    // The header's buttons, and a point of the chat below them.
    const SEARCH: (f32, f32) = (783.0, 59.0);
    const PINS: (f32, f32) = (867.0, 59.0);
    let mut gui = demo();
    let _ = gui.update(Message::OpenChannel("1001".into()));
    let _ = gui.update(Message::ToggleThreads);
    for (at, panel) in [
        (SEARCH, Some(Panel::Search)),
        (PINS, Some(Panel::Pins)),
        (PINS, None),
    ] {
        for m in click(&gui, at) {
            let _ = gui.update(m);
        }
        assert_eq!(gui.panel_shown(), panel);
    }
    // Below the header a click outside still closes it, and does nothing else.
    let _ = gui.update(Message::ToggleThreads);
    let sent = click(&gui, (180.0, 233.0));
    assert!(matches!(sent[..], [Message::ClosePanel]), "{sent:?}");
}

#[test]
fn a_long_thread_name_leaves_room_for_the_buttons() {
    use iced::advanced::{layout, widget::Tree};
    let renderer = software_renderer();
    let mut gui = demo();
    let _ = gui.update(Message::OpenThread("60003".into()));
    // Where the buttons on the right (the last four) are, in a 700 px chat.
    let buttons = |gui: &Gui| -> Vec<(f32, f32)> {
        let mut header = gui.channel_header("60003");
        let mut tree = Tree::new(&header);
        let limits = layout::Limits::new(iced::Size::ZERO, iced::Size::new(700.0, 44.0));
        let node = header.as_widget_mut().layout(&mut tree, &renderer, &limits);
        let row = &node.children()[0];
        let n = row.children().len();
        assert_eq!(n, 5, "title and four buttons");
        row.children()[1..]
            .iter()
            .map(|b| (row.bounds().x + b.bounds().x, b.bounds().width))
            .collect()
    };
    let short = buttons(&gui);
    let mut thread = gui.store.thread("60003").unwrap().clone();
    thread.name = Some("a very long name ".repeat(6));
    gui.store.upsert_thread(thread, "100");
    let long = buttons(&gui);
    assert_eq!(short, long, "the name moves the buttons");
    assert!(long.iter().all(|(x, w)| *w >= 30.0 && x + w <= 700.0), "{long:?}");
}

#[test]
fn threads_in_the_demo() {
    let mut gui = demo();
    let _ = gui.update(Message::OpenChannel("1001".into()));
    let _ = gui.update(Message::ToggleThreads);
    assert!(gui.panel_shown() == Some(Panel::Threads) && gui.popup_open());
    let _ = gui.view();
    // The archived ones only on request.
    assert!(gui.store.thread("59001").is_none());
    let _ = gui.update(Message::ThreadsTab(threads::Tab::Archived));
    assert!(gui.store.thread("59001").is_some());
    let _ = gui.view();

    // A thread we are not in: open, join, leave, write.
    let _ = gui.update(Message::OpenThread("60003".into()));
    assert!(gui.panel_shown().is_none());
    assert_eq!(gui.store.current.as_deref(), Some("60003"));
    let _ = gui.view();
    let _ = gui.update(Message::SetThreadJoined("60003".into(), true));
    assert!(gui.store.thread("60003").unwrap().joined());
    let _ = gui.update(Message::SetThreadJoined("60003".into(), false));
    assert!(!gui.store.thread("60003").unwrap().joined());
    let _ = gui.update(Message::ComposerChanged("Thanks".into()));
    let _ = gui.update(Message::Send);
    assert_eq!(gui.store.messages["60003"].last().unwrap().content, "Thanks");
    assert!(gui.store.messages["1001"].iter().all(|m| m.content != "Thanks"));
    // The list is the parent channel's, also from inside.
    let _ = gui.update(Message::ToggleThreads);
    assert_eq!(gui.panel_shown(), Some(Panel::Threads));
    let _ = gui.view();

    // Archived and locked: only reading, nothing to join.
    let _ = gui.update(Message::OpenThread("59001".into()));
    assert!(!gui.store.can_send("59001"));
    let _ = gui.update(Message::SetThreadJoined("59001".into(), true));
    assert!(!gui.store.thread("59001").unwrap().joined());
    let _ = gui.view();
    // Back to the channel.
    let _ = gui.update(Message::OpenThread("1001".into()));
    assert_eq!(gui.store.current.as_deref(), Some("1001"));

    // An answer to an older request is ignored.
    let _ = gui.update(Message::ToggleThreads);
    let _ = gui.update(Message::ThreadsLoaded {
        request: 0,
        result: Err("late".into()),
    });
    let _ = gui.view();
    // Direct messages have none; a hidden channel's cannot be opened.
    let _ = gui.update(Message::OpenThread("1005".into()));
    assert_eq!(gui.store.current.as_deref(), Some("1001"));
}

#[test]
fn channels_and_threads_from_their_menu() {
    use places::{Op, Page, PlaceMsg as P, Window};
    use rest::{Notify, ThreadChange};
    let mut gui = demo();
    let _ = gui.update(Message::OpenChannel("1001".into()));
    let send = |gui: &mut Gui, m: P| {
        let _ = gui.update(Message::Place(m));
        let _ = gui.view();
    };
    let at = iced::Point::ORIGIN;
    for id in ["1001", "1010", "1007", "60005", "5001"] {
        send(&mut gui, P::Menu(id.into(), at));
        assert!(gui.popup_open());
        for page in [Page::Mute, Page::Level, Page::Main] {
            send(&mut gui, P::Page(page));
        }
    }
    // The category mutes what is in it, and only that.
    send(
        &mut gui,
        P::Run(Op::Notify("1010".into(), Notify::Mute(Some(60)))),
    );
    assert!(gui.places.window.is_none());
    assert!(gui.store.is_muted("1003") && gui.store.is_muted("60005") && !gui.store.is_muted("1000"));
    assert!(gui.store.muted_itself("1010") && !gui.store.muted_itself("1003"));
    send(&mut gui, P::Run(Op::Notify("1010".into(), Notify::Unmute)));
    assert!(!gui.store.is_muted("1003"));
    send(&mut gui, P::Run(Op::Notify("5001".into(), Notify::Mute(None))));
    assert!(gui.store.is_muted("5001") && !gui.store.is_muted("5002"));

    // Our thread changes name; someone else's does not, without being a moderator.
    let mut ours = gui.store.thread("60005").unwrap().clone();
    ours.owner_id = Some("900".into());
    gui.store.upsert_thread(ours, "100");
    send(&mut gui, P::AskRename("60005".into()));
    send(&mut gui, P::Name("  ".into()));
    send(&mut gui, P::Confirm);
    assert!(gui.places.window.is_some(), "a name is needed");
    send(&mut gui, P::Name("Old laptops".into()));
    send(&mut gui, P::Confirm);
    assert_eq!(gui.store.channel_label("60005"), "#Old laptops");
    let close = |id: &str| P::Run(Op::Change(id.into(), ThreadChange::Archived(true)));
    send(&mut gui, close("60003"));
    send(&mut gui, close("60005"));
    assert!(!gui.store.thread("60003").unwrap().archived() && gui.store.thread("60005").unwrap().archived());
    send(&mut gui, P::Run(Op::Delete("60003".into())));
    assert!(gui.store.thread("60003").is_some(), "only moderators");

    // A thread from a message, a pin: a window first, and nothing in the demo.
    let id = gui.store.messages["1001"].last().unwrap().id.clone();
    let _ = gui.update(Message::OpenMessageMenu(id.clone(), at));
    let _ = gui.update(Message::MessageAction(context::Action::Pin(true)));
    assert!(matches!(gui.places.window, Some(Window::Pin { .. })));
    send(&mut gui, P::Confirm);
    send(&mut gui, P::AskThread("1001".into(), Some(id)));
    send(&mut gui, P::Close);
    // Not where we cannot: a direct message, a forum.
    for id in ["5001", "1007", "1004"] {
        send(&mut gui, P::AskThread(id.into(), None));
        assert_eq!(gui.places.window.is_some(), id == "1004", "{id}");
    }
}

#[test]
fn a_forum_in_the_demo() {
    use forum::ForumMsg as F;
    use places::PlaceMsg as P;
    let mut gui = demo();
    let _ = gui.update(Message::OpenChannel("1007".into()));
    let _ = gui.view();
    let names = |gui: &Gui, tag, new| -> Vec<String> {
        let posts = gui.store.posts("1007", tag, new);
        posts.iter().filter_map(|p| p.name.clone()).collect()
    };
    // The one kept at the top first.
    assert_eq!(
        names(&gui, None, false),
        [
            "Read me first",
            "Which build to start with?",
            "The game does not start"
        ]
    );
    assert_eq!(names(&gui, None, true)[1], "The game does not start");
    assert_eq!(names(&gui, Some("83"), false).len(), 1);
    for m in [
        F::Tag(Some("83".into())),
        F::ByCreation(true),
        F::Input("build".into()),
        F::Search,
        F::Tag(None),
        F::More,
        F::Loaded(0, Err("late".into())),
    ] {
        let _ = gui.update(Message::Forum(m));
        let _ = gui.view();
    }
    // No message can be written in the forum itself.
    assert!(!gui.store.can_send("1007") && gui.store.can_post("1007"));
    let _ = gui.update(Message::Place(P::AskPost("1007".into())));
    let _ = gui.update(Message::Place(P::Name("A guide".into())));
    let _ = gui.update(Message::Place(P::Tag("82".into())));
    let _ = gui.update(Message::Place(P::Confirm));
    assert!(gui.places.window.is_some(), "a message is needed");
    let _ = gui.view();
    let _ = gui.update(Message::Place(P::Close));
    let post = gui.store.posts("1007", None, false)[1].id.clone();
    let _ = gui.update(Message::OpenThread(post.clone()));
    assert!(gui.store.current.as_ref() == Some(&post) && gui.store.can_send(&post));
}

#[test]
fn search_by_person_and_day() {
    use search::{Filter, FilterMsg as F};
    let mut gui = demo();
    let _ = gui.update(Message::OpenChannel("1001".into()));
    let _ = gui.update(Message::ToggleSearch);
    let send = |gui: &mut Gui, m: F| {
        let _ = gui.update(Message::SearchFilter(m));
        let _ = gui.view();
    };
    send(&mut gui, F::Toggle(Filter::From));
    send(&mut gui, F::Input("giu".into()));
    send(&mut gui, F::Person("901".into(), "Giulia".into()));
    assert!(!gui.search.rows.is_empty() && gui.search.rows.iter().all(|r| r.author_id == "901"));
    send(&mut gui, F::Toggle(Filter::Until));
    send(&mut gui, F::Input("31/02/2026".into()));
    send(&mut gui, F::Day);
    assert!(!gui.search.rows.is_empty(), "not a day: nothing changes");
    send(&mut gui, F::Input("2020-01-31".into()));
    send(&mut gui, F::Day);
    assert!(gui.search.rows.is_empty());
    // Taken away with another click.
    send(&mut gui, F::Toggle(Filter::Until));
    assert!(!gui.search.rows.is_empty());
}

/// Not the demo: a gateway that records what would be sent, and no REST.
fn offline() -> (
    Gui,
    tokio::sync::mpsc::UnboundedReceiver<crate::discord::gateway::GatewayCommand>,
) {
    let mut gui = demo();
    gui.demo = false;
    let (link, commands) = crate::discord::gateway::commands();
    gui.gateway_link = Some(link);
    (gui, commands)
}

fn call_event(ringing: &[&str], inside: &[&str]) -> Message {
    let states: Vec<_> = inside
        .iter()
        .map(|u| serde_json::json!({"user_id": u, "channel_id": "5001"}))
        .collect();
    Message::Gateway(GatewayEvent::CallCreate(Box::new(
        serde_json::from_value(serde_json::json!({
            "channel_id": "5001", "ringing": ringing, "voice_states": states
        }))
        .unwrap(),
    )))
}

#[test]
fn a_private_call_is_answered_without_a_server() {
    use private_calls::CallMsg;
    let (mut gui, mut commands) = offline();
    let _ = gui.update(call_event(&["900"], &["901"]));
    assert_eq!(gui.store.incoming_calls(), ["5001"]);
    // Being called does nothing by itself.
    assert!(gui.voice.is_none() && commands.try_recv().is_err());
    let _ = gui.update(Message::Call(CallMsg::Answer("5001".into())));
    assert!(gui.store.incoming_calls().is_empty());
    let v = gui.voice.as_ref().unwrap();
    assert_eq!((v.guild_id.as_deref(), v.channel_id.as_str()), (None, "5001"));
    assert!(format!("{:?}", commands.try_recv().unwrap())
        .starts_with("VoiceState { guild_id: None, channel_id: Some(\"5001\")"));
    // Only the server of this very conversation counts.
    let server = |channel: &str| {
        Message::Gateway(GatewayEvent::VoiceServer(
            serde_json::from_value(serde_json::json!({
                "token": "t", "guild_id": null, "channel_id": channel, "endpoint": "x.discord.media"
            }))
            .unwrap(),
        ))
    };
    let _ = gui.update(server("5002"));
    assert!(gui.voice.as_ref().unwrap().server.is_none());
    let _ = gui.update(server("5001"));
    assert!(gui.voice.as_ref().unwrap().server.is_some());
}

#[test]
fn calling_waits_for_discords_answer() {
    use private_calls::{CallMsg, Calling};
    let (mut gui, mut commands) = offline();
    let allowed = |ok| {
        Message::Call(CallMsg::Allowed {
            channel_id: "5001".into(),
            result: Ok(ok),
        })
    };
    // An answer nobody waits for: nothing.
    let _ = gui.update(allowed(true));
    assert!(gui.voice.is_none());
    // Not allowed: said, and we do not go in.
    gui.calling = Some(Calling::Asking("5001".into()));
    let _ = gui.update(allowed(false));
    assert!(gui.voice.is_none() && gui.calling.is_none() && gui.status.is_some());
    // Allowed: we go in, and they ring when the call is on; once.
    gui.calling = Some(Calling::Asking("5001".into()));
    let _ = gui.update(allowed(true));
    assert_eq!(gui.calling, Some(Calling::Ringing("5001".into())));
    assert!(commands.try_recv().is_ok());
    let _ = gui.update(call_event(&[], &["900"]));
    assert!(gui.calling.is_none());
    // Hanging up first: nobody rings anymore.
    gui.calling = Some(Calling::Ringing("5001".into()));
    let _ = gui.update(Message::LeaveVoice);
    assert!(gui.calling.is_none());
    // A server's channel cannot be "called".
    let _ = gui.update(Message::Call(CallMsg::Start("1021".into())));
    assert!(gui.voice.is_none() && gui.calling.is_none());
}

#[test]
fn the_call_of_a_conversation_is_asked_once() {
    let (mut gui, mut commands) = offline();
    let _ = gui.open_channel("5001".into());
    let _ = gui.open_channel("1001".into());
    let _ = gui.open_channel("5001".into());
    let asked = std::iter::from_fn(|| commands.try_recv().ok())
        .filter(|c| format!("{c:?}").contains("CallConnect"))
        .count();
    assert_eq!(asked, 1);
}

#[test]
fn an_incoming_call_rings_until_it_is_answered_or_declined() {
    use private_calls::CallMsg;
    let mut gui = demo();
    assert!(!gui.rings() && gui.incoming_calls().is_none());
    gui.demo_incoming("5001");
    assert!(gui.rings() && gui.incoming_calls().is_some());
    // Turned off, or not to be disturbed: silent, but it still shows.
    let _ = gui.update(Message::Setting(settings::Change::CallRing(false)));
    assert!(!gui.rings() && gui.incoming_calls().is_some());
    let _ = gui.update(Message::Setting(settings::Change::CallRing(true)));
    let _ = gui.update(Message::Call(CallMsg::Decline("5001".into())));
    assert!(!gui.rings() && gui.incoming_calls().is_none() && gui.voice.is_none());
    // Declined, but the call goes on: the bar in the chat lets us in.
    let _ = gui.open_channel("5001".into());
    assert!(gui.store.has_call("5001"));
    let _ = gui.view();
    let _ = gui.update(Message::Call(CallMsg::Answer("5001".into())));
    assert!(gui.voice.is_some() && gui.call_shown());
    let _ = gui.view();
    let _ = gui.update(Message::LeaveVoice);
    assert!(!gui.store.has_call("5001"));
}

#[test]
fn calling_in_the_demo_rings_then_they_answer() {
    use private_calls::CallMsg;
    let mut gui = demo();
    // The group: both ring.
    let _ = gui.update(Message::Call(CallMsg::Start("5002".into())));
    assert_eq!(gui.store.rung_people("5002").len(), 2);
    assert!(gui.voice.is_some() && !gui.rings());
    let _ = gui.view();
    let _ = gui.update(Message::Call(CallMsg::DemoAnswered("5002".into())));
    assert!(gui.store.rung_people("5002").is_empty());
    assert_eq!(gui.store.voice_members("5002").len(), 2);
    // An answer after hanging up brings nobody back.
    let _ = gui.update(Message::LeaveVoice);
    let _ = gui.update(Message::Call(CallMsg::DemoAnswered("5002".into())));
    assert!(!gui.store.has_call("5002") && gui.store.voice_members("5002").is_empty());
}
