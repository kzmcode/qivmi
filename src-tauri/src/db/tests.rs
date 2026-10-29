use super::*;
use crate::models::*;

const ACC: &str = "acc1";

fn db() -> Db {
    let db = Db::open_in_memory().unwrap();
    db.upsert_account(ACC, "me@example.com", Some("Me")).unwrap();
    db
}

fn msg(gid: &str, peer: &str, date: i64) -> NewMessage {
    NewMessage {
        account_id: ACC.into(),
        gmail_id: gid.into(),
        thread_id: format!("t-{gid}"),
        rfc_message_id: Some(format!("<{gid}@x>")),
        references_hdr: None,
        peer_email: peer.into(),
        peer_name: None,
        from_email: peer.into(),
        from_name: None,
        to_emails: vec!["me@example.com".into()],
        subject: Some(format!("subj {gid}")),
        snippet: Some(format!("snip {gid}")),
        date,
        is_read: true,
        is_outgoing: false,
        has_attachments: false,
        category: "primary".into(),
        label_ids: vec!["INBOX".into()],
    }
}

fn unread(mut m: NewMessage) -> NewMessage {
    m.is_read = false;
    m.label_ids.push("UNREAD".into());
    m
}

fn hidden(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn list(db: &Db, hid: &[&str]) -> Vec<ConversationSummary> {
    db.list_conversations(ACC, &hidden(hid), &ConversationQuery::default()).unwrap()
}

#[test]
fn schema_and_fresh_dbs_are_isolated() {
    let a = db();
    let b = db();
    a.upsert_message(&msg("1", "a@x.com", 100)).unwrap();
    assert_eq!(a.count_messages(ACC).unwrap(), 1);
    assert_eq!(b.count_messages(ACC).unwrap(), 0);
}

#[test]
fn open_file_creates_dirs_and_reopens() {
    let dir = std::env::temp_dir().join(format!("qivmi-test-{}-{}", std::process::id(), now()));
    let path = dir.join("sub").join("qivmi.db");
    {
        let db = Db::open(&path).unwrap();
        db.upsert_account(ACC, "me@example.com", None).unwrap();
        db.upsert_message(&msg("1", "a@x.com", 100)).unwrap();
        assert_eq!(db.count_messages(ACC).unwrap(), 1);
    }
    let db = Db::open(&path).unwrap();
    assert_eq!(db.count_messages(ACC).unwrap(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

fn now() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
}

#[test]
fn account_deletion_scrubs_db_wal_and_preserves_other_account() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("qivmi-purge-test-{}", now()));
    let path = dir.join("qivmi.db");
    let db = Db::open(&path).unwrap();
    db.upsert_account(ACC, "me@example.com", None).unwrap();
    db.upsert_account("other", "other@example.com", None).unwrap();
    let (mid, conv, _) = db.upsert_message(&msg("deleted", "peer@example.com", 1)).unwrap();
    let marker = "SensitiveDeletedBodyUniqueMarker";
    db.set_message_body(mid, &marker.repeat(200), None, Some("<p>private HTML</p>"), false, &[]).unwrap();
    db.save_draft(conv, "SensitiveDeletedDraftUniqueMarker").unwrap();
    db.outbox_push(ACC, Some(conv), b"SensitiveDeletedOutboxUniqueMarker", None).unwrap();
    let mut other = msg("keep", "kept@example.com", 2);
    other.account_id = "other".into();
    let (other_id, _, _) = db.upsert_message(&other).unwrap();
    db.set_message_body(other_id, "kept searchable body", None, None, false, &[]).unwrap();
    assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
    for file in [&path, &path.with_extension("db-wal"), &path.with_extension("db-shm")] {
        assert_eq!(std::fs::metadata(file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    db.delete_account(ACC).unwrap();
    assert_eq!(db.count_messages(ACC).unwrap(), 0);
    assert_eq!(db.count_messages("other").unwrap(), 1);
    let hits = db.search(&SearchQuery { account_id: "other".into(), text: Some("searchable".into()), date_from: None, date_to: None, limit: None }).unwrap();
    assert_eq!(hits.len(), 1);
    let check = || {
        for file in [&path, &path.with_extension("db-wal")] {
            let bytes = std::fs::read(file).unwrap_or_default();
            for value in [marker, "SensitiveDeletedDraftUniqueMarker", "SensitiveDeletedOutboxUniqueMarker"] {
                assert!(!bytes.windows(value.len()).any(|b| b == value.as_bytes()), "deleted content remains in {}", file.display());
            }
        }
    };
    check();
    drop(db);
    check();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let reopened = Db::open(&path).unwrap();
    assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    drop(reopened);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn opening_legacy_db_scrubs_previous_deletions() {
    let dir = std::env::temp_dir().join(format!("qivmi-legacy-purge-test-{}", now()));
    let path = dir.join("qivmi.db");
    let marker = "LegacyDeletedSecret_zqv";
    {
        let db = Db::open(&path).unwrap();
        db.w().execute_batch("PRAGMA secure_delete=OFF; PRAGMA user_version=1;
            INSERT INTO messages_fts(messages_fts, rank) VALUES('secure-delete', 0);").unwrap();
        db.upsert_account(ACC, "me@example.com", None).unwrap();
        let (mid, _, _) = db.upsert_message(&msg("legacy", "peer@example.com", 1)).unwrap();
        db.set_message_body(mid, &marker.repeat(200), None, None, false, &[]).unwrap();
        db.w().execute("UPDATE messages SET body_text='replacement' WHERE id=?1", [mid]).unwrap();
    }
    assert!(std::fs::read(&path).unwrap().windows(marker.len()).any(|b| b == marker.as_bytes()));
    let db = Db::open(&path).unwrap();
    assert_eq!(db.w().query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), schema::CURRENT_VERSION);
    assert_eq!(db.w().query_row("PRAGMA secure_delete", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    {
        let writer = db.w();
        writer.execute_batch("CREATE VIRTUAL TABLE temp.review_vocab USING fts5vocab(main, messages_fts, 'row');").unwrap();
        let stale: i64 = writer.query_row("SELECT count(*) FROM review_vocab WHERE term='zqv'", [], |r| r.get(0)).unwrap();
        assert_eq!(stale, 0);
    }
    for file in [&path, &path.with_extension("db-wal")] {
        assert!(!std::fs::read(file).unwrap_or_default().windows(marker.len()).any(|b| b == marker.as_bytes()));
    }
    drop(db);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn upsert_and_conversation_aggregation() {
    let db = db();
    let mut m1 = msg("1", "a@x.com", 100);
    m1.peer_name = Some("Alice".into());
    let (id1, c1, ins1) = db.upsert_message(&m1).unwrap();
    assert!(ins1);
    let (_, c2, ins2) = db.upsert_message(&unread(msg("2", "a@x.com", 300))).unwrap();
    assert!(ins2);
    assert_eq!(c1, c2);
    // older message arriving later must not change last_*
    db.upsert_message(&unread(msg("3", "a@x.com", 200))).unwrap();
    let conv = db.get_conversation(c1).unwrap().unwrap();
    assert_eq!(conv.last_message_at, 300);
    assert_eq!(conv.last_snippet.as_deref(), Some("snip 2"));
    assert_eq!(conv.unread_count, 2);
    assert_eq!(conv.peer_name.as_deref(), Some("Alice"));

    // re-upsert existing: not inserted, id stable, empty peer name does not clear
    let mut again = msg("1", "a@x.com", 100);
    again.peer_name = Some("".into());
    let (id1b, _, ins) = db.upsert_message(&again).unwrap();
    assert!(!ins);
    assert_eq!(id1, id1b);
    assert_eq!(db.get_conversation(c1).unwrap().unwrap().peer_name.as_deref(), Some("Alice"));

    // peer_name update when a new non-empty one is given
    let mut m4 = msg("4", "a@x.com", 50);
    m4.peer_name = Some("Alice B".into());
    db.upsert_message(&m4).unwrap();
    assert_eq!(db.get_conversation(c1).unwrap().unwrap().peer_name.as_deref(), Some("Alice B"));

    assert_eq!(db.find_conversation(ACC, "a@x.com").unwrap(), Some(c1));
    assert_eq!(db.find_conversation(ACC, "zzz@x.com").unwrap(), None);
}

#[test]
fn bulk_upsert_in_order() {
    let db = db();
    let ms = vec![msg("1", "a@x.com", 1), msg("2", "b@x.com", 2), msg("3", "a@x.com", 3)];
    let r = db.upsert_messages(&ms).unwrap();
    assert_eq!(r.len(), 3);
    assert_eq!(r[0].1, r[2].1);
    assert_ne!(r[0].1, r[1].1);
    assert!(r.iter().all(|x| x.2));
    assert_eq!(db.existing_gmail_ids(ACC, &["1".into(), "9".into(), "3".into()]).unwrap(), vec!["1", "3"]);
    assert_eq!(db.gmail_ids_since(ACC, 2).unwrap().len(), 2);
}

#[test]
fn list_sorting_and_filter() {
    let db = db();
    db.upsert_message(&msg("1", "old@x.com", 100)).unwrap();
    db.upsert_message(&msg("2", "new@x.com", 500)).unwrap();
    let mut u = unread(msg("3", "unread@x.com", 50));
    u.peer_name = Some("Zed Unread".into());
    db.upsert_message(&u).unwrap();
    let (_, muted_c, _) = db.upsert_message(&unread(msg("4", "muted@x.com", 900))).unwrap();
    db.set_muted(muted_c, true).unwrap();

    let l = list(&db, &[]);
    let order: Vec<_> = l.iter().map(|c| c.peer_email.as_str()).collect();
    // Newest first regardless of unread; muted last.
    assert_eq!(order, vec!["new@x.com", "old@x.com", "unread@x.com", "muted@x.com"]);
    assert!(l[3].is_muted);

    let f = db
        .list_conversations(ACC, &[], &ConversationQuery { filter: Some("ZED".into()) })
        .unwrap();
    assert_eq!(f.len(), 1);
    let f = db
        .list_conversations(ACC, &[], &ConversationQuery { filter: Some("NEW@X".into()) })
        .unwrap();
    assert_eq!(f.len(), 1);
    // wildcard chars are literal
    let f = db
        .list_conversations(ACC, &[], &ConversationQuery { filter: Some("%".into()) })
        .unwrap();
    assert!(f.is_empty());
}

#[test]
fn category_hiding() {
    let db = db();
    let mut promo = unread(msg("p1", "shop@x.com", 1000));
    promo.category = "promotions".into();
    db.upsert_message(&promo).unwrap();
    // mixed conversation: primary old read + promo newer unread
    db.upsert_message(&msg("m1", "mix@x.com", 100)).unwrap();
    let mut mp = unread(msg("m2", "mix@x.com", 900));
    mp.category = "promotions".into();
    db.upsert_message(&mp).unwrap();

    let all = list(&db, &[]);
    assert_eq!(all.len(), 2);
    let vis = list(&db, &["promotions"]);
    assert_eq!(vis.len(), 1);
    assert_eq!(vis[0].peer_email, "mix@x.com");
    assert_eq!(vis[0].last_message_at, 100);
    assert_eq!(vis[0].last_snippet.as_deref(), Some("snip m1"));
    assert_eq!(vis[0].unread_count, 0);

    assert_eq!(db.unread_total(&[]).unwrap(), 2);
    assert_eq!(db.unread_total(&hidden(&["promotions"])).unwrap(), 0);
}

#[test]
fn unread_total_excludes_muted_across_accounts() {
    let db = db();
    db.upsert_account("acc2", "b@example.com", None).unwrap();
    db.upsert_message(&unread(msg("1", "a@x.com", 1))).unwrap();
    let mut other = unread(msg("2", "b@x.com", 2));
    other.account_id = "acc2".into();
    let (_, c, _) = db.upsert_message(&other).unwrap();
    assert_eq!(db.unread_total(&[]).unwrap(), 2);
    db.set_muted(c, true).unwrap();
    assert_eq!(db.unread_total(&[]).unwrap(), 1);
}

#[test]
fn paging_cursors() {
    let db = db();
    let mut conv = 0;
    for i in 1..=10 {
        conv = db.upsert_message(&msg(&format!("g{i}"), "a@x.com", i * 10)).unwrap().1;
    }
    // same date tie-break
    db.upsert_message(&msg("tie", "a@x.com", 100)).unwrap();
    let p = db.get_messages_page(conv, None, 4).unwrap();
    assert_eq!(p.messages.len(), 4);
    assert!(p.has_more_before);
    let dates: Vec<_> = p.messages.iter().map(|m| (m.date, m.gmail_id.clone())).collect();
    assert_eq!(dates, vec![(80, "g8".into()), (90, "g9".into()), (100, "g10".into()), (100, "tie".into())]);

    let first = &p.messages[0];
    let cur = MessageCursor { date: first.date, id: first.id };
    let p2 = db.get_messages_page(conv, Some(&cur), 4).unwrap();
    assert_eq!(p2.messages.iter().map(|m| m.date).collect::<Vec<_>>(), vec![40, 50, 60, 70]);
    assert!(p2.has_more_before);
    let cur = MessageCursor { date: p2.messages[0].date, id: p2.messages[0].id };
    let p3 = db.get_messages_page(conv, Some(&cur), 4).unwrap();
    assert_eq!(p3.messages.len(), 3);
    assert!(!p3.has_more_before);

    // exact fit: no more
    let all = db.get_messages_page(conv, None, 11).unwrap();
    assert_eq!(all.messages.len(), 11);
    assert!(!all.has_more_before);

    // after
    let last = &p3.messages[2];
    let a = db.get_messages_after(conv, &MessageCursor { date: last.date, id: last.id }, 3).unwrap();
    assert_eq!(a.messages.iter().map(|m| m.date).collect::<Vec<_>>(), vec![40, 50, 60]);
    assert!(a.has_more_after);
    assert!(a.has_more_before);
    let newest = &p.messages[3];
    let a = db.get_messages_after(conv, &MessageCursor { date: newest.date, id: newest.id }, 3).unwrap();
    assert!(a.messages.is_empty() && !a.has_more_after);
}

#[test]
fn paging_around() {
    let db = db();
    let mut ids = vec![];
    let mut conv = 0;
    for i in 1..=10 {
        let (id, c, _) = db.upsert_message(&msg(&format!("g{i}"), "a@x.com", i * 10)).unwrap();
        ids.push(id);
        conv = c;
    }
    let _ = conv;
    let p = db.get_messages_around(ids[4], 4).unwrap();
    let dates: Vec<_> = p.messages.iter().map(|m| m.date).collect();
    assert_eq!(dates, vec![30, 40, 50, 60, 70]);
    assert!(p.has_more_before && p.has_more_after);
    let p = db.get_messages_around(ids[0], 4).unwrap();
    assert_eq!(p.messages.first().unwrap().date, 10);
    assert!(!p.has_more_before && p.has_more_after);
    let p = db.get_messages_around(ids[9], 4).unwrap();
    assert_eq!(p.messages.last().unwrap().date, 100);
    assert!(p.has_more_before && !p.has_more_after);
    assert!(db.get_messages_around(99999, 4).is_err());
}

#[test]
fn body_roundtrip_html_and_attachments() {
    let db = db();
    let (id, conv, _) = db.upsert_message(&msg("1", "a@x.com", 10)).unwrap();
    assert_eq!(db.messages_needing_body(ACC, None, 10).unwrap(), vec![(id, "1".to_string())]);
    assert!(db.messages_needing_body(ACC, Some(conv + 1), 10).unwrap().is_empty());
    let page = db.get_messages_page(conv, None, 10).unwrap();
    assert!(!page.messages[0].has_html);
    assert_eq!(page.messages[0].body_state, 0);

    let atts = vec![
        NewAttachment { gmail_attachment_id: "att1".into(), filename: "a.pdf".into(), mime_type: Some("application/pdf".into()), size: Some(5), content_id: None },
        NewAttachment { gmail_attachment_id: "att2".into(), filename: "i.png".into(), mime_type: None, size: None, content_id: Some("cid1".into()) },
    ];
    let html = "<p>こんにちは</p>".repeat(100);
    db.set_message_body(id, "本文", Some("> 引用"), Some(&html), false, &atts).unwrap();
    assert_eq!(db.get_message_html(id).unwrap().as_deref(), Some(html.as_str()));
    let v = &db.get_messages_page(conv, None, 10).unwrap().messages[0];
    assert!(v.has_html && !v.html_only);
    assert_eq!(v.body_state, 1);
    assert_eq!(v.body_text.as_deref(), Some("本文"));
    assert_eq!(v.quoted_text.as_deref(), Some("> 引用"));
    assert_eq!(v.attachments.len(), 2);
    assert_eq!(v.attachments[1].content_id.as_deref(), Some("cid1"));
    assert!(db.messages_needing_body(ACC, None, 10).unwrap().is_empty());

    // replace attachments, no html
    db.set_message_body(id, "x", None, None, true, &atts[..1]).unwrap();
    assert_eq!(db.attachments_for_message(id).unwrap().len(), 1);
    assert_eq!(db.get_message_html(id).unwrap(), None);
    let ar = db.attachments_for_message(id).unwrap().remove(0);
    let got = db.get_attachment(ar.id).unwrap().unwrap();
    assert_eq!(got.message_gmail_id, "1");
    assert_eq!(got.account_id, ACC);
    assert!(db.get_message(id).unwrap().is_some());
    assert!(db.get_message_by_gmail_id(ACC, "1").unwrap().is_some());
    assert!(db.get_message_by_gmail_id(ACC, "nope").unwrap().is_none());
    assert_eq!(db.oldest_message_date(conv).unwrap(), Some(10));
}

#[test]
fn fts_japanese_and_like_fallback() {
    let db = db();
    let mut m = msg("1", "a@x.com", 1000);
    m.peer_name = Some("田中".into());
    let (id, conv, _) = db.upsert_message(&m).unwrap();
    db.set_message_body(id, "今日は会議があります。よろしくお願いします。", Some("> 昔の引用 秘密"), None, false, &[]).unwrap();
    let (id2, _, _) = db.upsert_message(&msg("2", "b@x.com", 2000)).unwrap();
    db.set_message_body(id2, "明日は休みです 100% done_ok", None, None, false, &[]).unwrap();

    let q = |text: &str| SearchQuery { account_id: ACC.into(), text: Some(text.into()), date_from: None, date_to: None, limit: None };
    let r = db.search(&q("会議が")).unwrap();
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].message_id, id);
    assert_eq!(r[0].conversation_id, conv);
    assert_eq!(r[0].peer_name.as_deref(), Some("田中"));
    assert!(r[0].excerpt.contains("会議が"));

    let r = db.search(&q("会議")).unwrap();
    assert_eq!(r.len(), 1);
    assert!(r[0].excerpt.contains("会議"));
    // quoted text is not searched
    assert!(db.search(&q("秘密")).unwrap().is_empty());
    // case-insensitive FTS, quotes are escaped
    assert_eq!(db.search(&q("DONE_OK")).unwrap().len(), 1);
    assert!(db.search(&q("\"AND OR* NEAR(")).unwrap().is_empty());
    // wildcards are literal in LIKE route
    assert!(db.search(&q("%")).unwrap().len() == 1);
    assert!(db.search(&q("_")).unwrap().len() == 1);
    // subject hit via FTS
    assert_eq!(db.search(&q("subj 2")).unwrap().len(), 1);
    // different account yields nothing
    let mut other = q("会議");
    other.account_id = "nope".into();
    assert!(db.search(&other).unwrap().is_empty());
}

#[test]
fn search_date_range_and_order() {
    let db = db();
    for (i, d) in [1000i64, 2000, 3000].iter().enumerate() {
        let (id, _, _) = db.upsert_message(&msg(&format!("g{i}"), "a@x.com", *d)).unwrap();
        db.set_message_body(id, "hello world", None, None, false, &[]).unwrap();
    }
    let mut q = SearchQuery { account_id: ACC.into(), text: None, date_from: Some(2000), date_to: Some(3000), limit: None };
    let r = db.search(&q).unwrap();
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].date, 2000);
    q.text = Some("hello".into());
    q.date_from = Some(1000);
    q.date_to = None;
    let r = db.search(&q).unwrap();
    assert_eq!(r.iter().map(|h| h.date).collect::<Vec<_>>(), vec![3000, 2000, 1000]);
    q.limit = Some(2);
    assert_eq!(db.search(&q).unwrap().len(), 2);
    q.text = Some("   ".into());
    q.limit = None;
    assert_eq!(db.search(&q).unwrap().len(), 3);
}

#[test]
fn fts_stays_in_sync_on_delete_and_update() {
    let db = db();
    let (id, _, _) = db.upsert_message(&msg("1", "a@x.com", 1)).unwrap();
    db.set_message_body(id, "alpha bravo charlie", None, None, false, &[]).unwrap();
    let q = |t: &str| SearchQuery { account_id: ACC.into(), text: Some(t.into()), date_from: None, date_to: None, limit: None };
    assert_eq!(db.search(&q("bravo")).unwrap().len(), 1);
    db.set_message_body(id, "delta echo foxtrot", None, None, false, &[]).unwrap();
    assert!(db.search(&q("bravo")).unwrap().is_empty());
    assert_eq!(db.search(&q("echo")).unwrap().len(), 1);
    db.delete_message(ACC, "1").unwrap();
    assert!(db.search(&q("echo")).unwrap().is_empty());
}

#[test]
fn mark_read_updates_counts() {
    let db = db();
    let (a, conv, _) = db.upsert_message(&unread(msg("1", "a@x.com", 1))).unwrap();
    let (b, _, _) = db.upsert_message(&unread(msg("2", "a@x.com", 2))).unwrap();
    let (c, _, _) = db.upsert_message(&msg("3", "a@x.com", 3)).unwrap();
    assert_eq!(db.get_conversation(conv).unwrap().unwrap().unread_count, 2);
    let mut got = db.mark_read(&[a, c, 9999]).unwrap();
    got.sort();
    assert_eq!(got, vec!["1"]);
    assert_eq!(db.get_conversation(conv).unwrap().unwrap().unread_count, 1);
    assert_eq!(db.mark_read(&[a, b]).unwrap(), vec!["2"]);
    assert_eq!(db.get_conversation(conv).unwrap().unwrap().unread_count, 0);
    assert!(db.get_message(b).unwrap().unwrap().is_read);
}

#[test]
fn conversation_read_and_trash_helpers() {
    let db = db();
    let (a, conv, _) = db.upsert_message(&unread(msg("1", "a@x.com", 1))).unwrap();
    let (b, _, _) = db.upsert_message(&unread(msg("2", "a@x.com", 2))).unwrap();
    let (c, _, _) = db.upsert_message(&msg("3", "a@x.com", 3)).unwrap();
    let (_, other, _) = db.upsert_message(&unread(msg("4", "b@x.com", 4))).unwrap();
    let mut u = db.unread_message_ids(conv).unwrap();
    u.sort();
    assert_eq!(u, vec![a, b]);
    let mut all = db.message_ids_of_conversation(conv).unwrap();
    all.sort();
    assert_eq!(all, vec![a, b, c]);
    db.save_draft(conv, "{}").unwrap();
    db.delete_message(ACC, "1").unwrap();
    assert!(!db.delete_conversation_if_empty(conv).unwrap());
    db.delete_message(ACC, "2").unwrap();
    db.delete_message(ACC, "3").unwrap();
    assert!(db.delete_conversation_if_empty(conv).unwrap());
    assert!(db.get_conversation(conv).unwrap().is_none());
    assert!(db.get_draft(conv).unwrap().is_none());
    assert!(db.get_conversation(other).unwrap().is_some());
}

#[test]
fn update_labels_recomputes() {
    let db = db();
    let (id, conv, _) = db.upsert_message(&unread(msg("1", "a@x.com", 1))).unwrap();
    assert_eq!(db.get_conversation(conv).unwrap().unwrap().unread_count, 1);
    let labels: Vec<String> = vec!["INBOX".into(), "CATEGORY_PROMOTIONS".into()];
    assert_eq!(db.update_labels(ACC, "1", &labels).unwrap(), Some(conv));
    assert_eq!(db.get_conversation(conv).unwrap().unwrap().unread_count, 0);
    assert!(db.get_message(id).unwrap().unwrap().is_read);
    // promotions now hidden
    assert!(list(&db, &["promotions"]).is_empty());
    for (label, cat) in [("CATEGORY_SOCIAL", "social"), ("CATEGORY_UPDATES", "updates"), ("CATEGORY_FORUMS", "forums"), ("INBOX", "primary")] {
        db.update_labels(ACC, "1", &["UNREAD".into(), label.into()]).unwrap();
        let c = db.r().query_row("SELECT category, is_read, label_ids FROM messages WHERE id = ?1", [id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))).unwrap();
        assert_eq!(c.0, cat);
        assert_eq!(c.1, 0);
        assert!(c.2.contains("UNREAD"));
    }
    assert_eq!(db.update_labels(ACC, "missing", &[]).unwrap(), None);
}

#[test]
fn delete_message_refreshes_conversation() {
    let db = db();
    db.upsert_message(&unread(msg("1", "a@x.com", 1))).unwrap();
    let (_, conv, _) = db.upsert_message(&msg("2", "a@x.com", 2)).unwrap();
    assert_eq!(db.delete_message(ACC, "2").unwrap(), Some(conv));
    let c = db.get_conversation(conv).unwrap().unwrap();
    assert_eq!(c.last_message_at, 1);
    assert_eq!(c.last_snippet.as_deref(), Some("snip 1"));
    assert_eq!(db.delete_message(ACC, "2").unwrap(), None);
}

#[test]
fn delete_account_removes_everything() {
    let db = db();
    db.upsert_account("acc2", "b@example.com", None).unwrap();
    let (id, conv, _) = db.upsert_message(&msg("1", "a@x.com", 1)).unwrap();
    db.set_message_body(id, "hello", None, Some("<p>x</p>"), false, &[NewAttachment { gmail_attachment_id: "a".into(), filename: "f".into(), mime_type: None, size: None, content_id: None }]).unwrap();
    db.save_draft(conv, "{}").unwrap();
    db.outbox_push(ACC, Some(conv), b"raw", None).unwrap();
    let mut keep = msg("k", "k@x.com", 5);
    keep.account_id = "acc2".into();
    let (_, kconv, _) = db.upsert_message(&keep).unwrap();
    db.outbox_push("acc2", None, b"keep", None).unwrap();

    db.delete_account(ACC).unwrap();
    assert!(db.get_account(ACC).unwrap().is_none());
    assert_eq!(db.count_messages(ACC).unwrap(), 0);
    assert!(db.get_conversation(conv).unwrap().is_none());
    assert!(db.get_draft(conv).unwrap().is_none());
    assert!(db.attachments_for_message(id).unwrap().is_empty());
    assert_eq!(db.outbox_list().unwrap().len(), 1);
    assert!(db.get_conversation(kconv).unwrap().is_some());
    assert_eq!(db.list_accounts().unwrap().len(), 1);
    // fts cleaned
    let q = SearchQuery { account_id: ACC.into(), text: Some("hello".into()), date_from: None, date_to: None, limit: None };
    assert!(db.search(&q).unwrap().is_empty());
}

#[test]
fn reply_target_prefers_incoming() {
    let db = db();
    db.upsert_message(&msg("in1", "a@x.com", 10)).unwrap();
    let mut out = msg("out1", "a@x.com", 20);
    out.is_outgoing = true;
    let (_, conv, _) = db.upsert_message(&out).unwrap();
    assert_eq!(db.reply_target(conv).unwrap().unwrap().gmail_id, "in1");
    // only outgoing
    let mut o2 = msg("out2", "b@x.com", 5);
    o2.is_outgoing = true;
    let (_, c2, _) = db.upsert_message(&o2).unwrap();
    assert_eq!(db.reply_target(c2).unwrap().unwrap().gmail_id, "out2");
    assert!(db.reply_target(9999).unwrap().is_none());
}

#[test]
fn accounts_flags() {
    let db = db();
    let a = db.get_account(ACC).unwrap().unwrap();
    assert!(!a.needs_reauth && !a.initial_sync_done && a.history_id.is_none());
    db.set_history_id(ACC, "123").unwrap();
    db.set_needs_reauth(ACC, true).unwrap();
    db.set_initial_sync_done(ACC, true).unwrap();
    db.set_watch_expires_at(ACC, Some(99)).unwrap();
    let a = db.get_account(ACC).unwrap().unwrap();
    assert_eq!(a.history_id.as_deref(), Some("123"));
    assert!(a.needs_reauth && a.initial_sync_done);
    assert_eq!(a.watch_expires_at, Some(99));
    // upsert keeps state, updates name
    db.upsert_account(ACC, "me@example.com", Some("New")).unwrap();
    let a = db.get_account(ACC).unwrap().unwrap();
    assert_eq!(a.display_name.as_deref(), Some("New"));
    assert_eq!(a.history_id.as_deref(), Some("123"));
}

#[test]
fn settings_default_and_roundtrip() {
    let db = db();
    let d = db.get_settings().unwrap();
    assert_eq!(d.hidden_categories, Settings::default().hidden_categories);
    assert_eq!(d.sidebar_width, 280);
    let mut s = d.clone();
    s.hidden_categories = vec!["updates".into()];
    s.notifications_enabled = false;
    s.pubsub_topic = Some("projects/p/topics/t".into());
    s.sidebar_width = 333;
    db.save_settings(&s).unwrap();
    let g = db.get_settings().unwrap();
    assert_eq!(g.hidden_categories, vec!["updates"]);
    assert!(!g.notifications_enabled);
    assert_eq!(g.pubsub_topic.as_deref(), Some("projects/p/topics/t"));
    assert_eq!(g.sidebar_width, 333);
}

#[test]
fn drafts_and_flags() {
    let db = db();
    let (_, conv, _) = db.upsert_message(&msg("1", "a@x.com", 1)).unwrap();
    assert!(db.get_draft(conv).unwrap().is_none());
    db.save_draft(conv, "{\"a\":1}").unwrap();
    db.save_draft(conv, "{\"a\":2}").unwrap();
    assert_eq!(db.get_draft(conv).unwrap().unwrap().content_json, "{\"a\":2}");
    db.delete_draft(conv).unwrap();
    assert!(db.get_draft(conv).unwrap().is_none());
    db.set_allow_remote_images(conv, true).unwrap();
    assert!(db.get_conversation(conv).unwrap().unwrap().allow_remote_images);
}

#[test]
fn outbox_lifecycle() {
    let db = db();
    let id1 = db.outbox_push(ACC, None, b"abc", Some("t1")).unwrap();
    let id2 = db.outbox_push(ACC, Some(7), &[0, 1, 2], None).unwrap();
    db.outbox_bump_attempts(id1).unwrap();
    db.outbox_bump_attempts(id1).unwrap();
    let l = db.outbox_list().unwrap();
    assert_eq!(l.len(), 2);
    assert_eq!(l[0].id, id1);
    assert_eq!(l[0].attempts, 2);
    assert_eq!(l[0].raw, b"abc");
    assert_eq!(l[0].thread_id.as_deref(), Some("t1"));
    assert_eq!(l[1].conversation_id, Some(7));
    db.outbox_remove(id1).unwrap();
    assert_eq!(db.outbox_list().unwrap()[0].id, id2);
    db.optimize().unwrap();
}

#[test]
fn list_is_fast_for_many_messages() {
    let db = db();
    let ms: Vec<_> = (0..18000)
        .map(|i| {
            let mut m = msg(&format!("g{i}"), &format!("p{}@x.com", i % 300), i);
            m.is_read = i % 7 != 0;
            m
        })
        .collect();
    db.upsert_messages(&ms).unwrap();
    let t = std::time::Instant::now();
    let l = list(&db, &["promotions"]);
    assert_eq!(l.len(), 300);
    assert!(t.elapsed().as_millis() < 1000, "slow: {:?}", t.elapsed());
}
