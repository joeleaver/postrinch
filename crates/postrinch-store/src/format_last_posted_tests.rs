//! Upgrading a store of format 7, which kept no last posts: when each
//! account last posted in each of its places is found from its messages.

use super::*;

const GENERAL: &str = "https://groups.example/api/groups/g1/channels/general";
const HELP: &str = "https://groups.example/api/groups/g1/channels/help";
const QUIET: &str = "https://groups.example/api/groups/g1/channels/quiet";
const BOB: &str = "bob@other.example";

/// A message of `account`'s copy of `place`, by `author`, as format 7
/// wrote it.
fn put_by(db: &Database, account: &str, place: &str, id: &str, author: &str, created: i64) {
    let fields = FieldsBuilder::new()
        .str("key", format!("{account}\u{1f}{place}\u{1f}{id}"))
        .str("author", author)
        .str("kind", "message")
        .bool("deleted", false)
        .bool("mentions_me", false)
        .str("place", format!("{account}\u{1f}{place}"))
        .datetime("created", created)
        .i64("seq", 0)
        .bool("unread", true)
        .build();
    db.create("SocialMessage", fields).unwrap();
}

#[test]
fn each_place_keeps_when_its_account_last_posted_there() {
    let dir = tempfile::tempdir().unwrap();
    let released = RELEASED[3];
    assert_eq!(released.0, 7);
    released_store(dir.path(), released);
    {
        let schema = released.1.replace("\r\n", "\n");
        let schema = rhypedb_schema::parser::parse_schema(&schema).unwrap();
        let db = Database::open(schema, dir.path().join("db")).unwrap();
        put_by(&db, ADA, GENERAL, "a1", ADA, 10);
        put_by(&db, ADA, GENERAL, "a2", ADA, 30);
        put_by(&db, ADA, GENERAL, "b1", BOB, 50);
        // In another spelling, her own still.
        put_by(&db, ADA, HELP, "a3", "Ada@Groups.Example", 40);
        put_by(&db, ADA, QUIET, "b2", BOB, 60);
        // Bob's copy of the channel holds her messages too: not his.
        put_by(&db, BOB, GENERAL, "a2", ADA, 30);
        put_by(&db, BOB, GENERAL, "b3", BOB, 20);
    }

    for _ in 0..2 {
        let store = Store::open(dir.path()).expect("it opens");
        assert_eq!(recorded_format(&store), CURRENT);
        let posted = |account, place| store.social_last_posted(account, place).unwrap();
        assert_eq!(posted(ADA, GENERAL), Some(30));
        assert_eq!(posted(ADA, HELP), Some(40));
        assert_eq!(posted(ADA, QUIET), None);
        assert_eq!(posted(BOB, GENERAL), Some(20));
        assert_eq!(posted(BOB, HELP), None);
    }
}

#[test]
fn the_step_is_safe_to_run_again() {
    let dir = tempfile::tempdir().unwrap();
    let released = RELEASED[3];
    released_store(dir.path(), released);
    {
        let schema = released.1.replace("\r\n", "\n");
        let schema = rhypedb_schema::parser::parse_schema(&schema).unwrap();
        let db = Database::open(schema, dir.path().join("db")).unwrap();
        put_by(&db, ADA, GENERAL, "a1", ADA, 10);
    }
    let store = Store::open(dir.path()).expect("it opens");
    store.keep_last_posts().unwrap();
    assert_eq!(store.social_last_posted(ADA, GENERAL).unwrap(), Some(10));
    assert_eq!(store.db.count_type("SocialLastPosted").unwrap(), 1);
}
