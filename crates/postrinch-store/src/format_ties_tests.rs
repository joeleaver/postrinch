//! Upgrading a store whose social messages had no `seq`: those of a place
//! made in one instant come in the order format 5 showed them: by id, as
//! text.

use super::*;

/// A message of `place` made at `created`, as format 5 wrote it.
fn put_at(db: &Database, place: &str, id: &str, created: i64) {
    let fields = FieldsBuilder::new()
        .str("key", format!("{ADA}\u{1f}{place}\u{1f}{id}"))
        .str("author", ADA)
        .str("kind", "message")
        .bool("deleted", false)
        .bool("mentions_me", false)
        .str("place", format!("{ADA}\u{1f}{place}"))
        .datetime("created", created)
        .bool("unread", true)
        .build();
    db.create("SocialMessage", fields).unwrap();
}

#[test]
fn messages_of_one_instant_come_in_the_order_they_were_shown() {
    const GENERAL: &str = "https://groups.example/api/groups/g1/channels/general";
    const HELP: &str = "https://groups.example/api/groups/g1/channels/help";
    let dir = tempfile::tempdir().unwrap();
    let released = RELEASED[2];
    released_store(dir.path(), released);
    {
        let schema = released.1.replace("\r\n", "\n");
        let schema = rhypedb_schema::parser::parse_schema(&schema).unwrap();
        let db = Database::open(schema, dir.path().join("db")).unwrap();
        // Kept "9" then "10", but shown, as text, "10" first: what the
        // person saw does not move.
        put_at(&db, GENERAL, "9", 5_000);
        put_at(&db, HELP, "1", 5_000);
        put_at(&db, GENERAL, "10", 5_000);
        put_at(&db, GENERAL, "2", 4_000);
        put_at(&db, GENERAL, "11", 5_000);
    }

    let store = Store::open(dir.path()).expect("it opens");
    assert_eq!(recorded_format(&store), CURRENT);
    let ids = |place| -> Vec<String> {
        let found = store.social_place_message_ids(ADA, place).unwrap();
        found.into_iter().map(|(_, id)| id).collect()
    };
    // Newest first: "9" is the greatest of its instant as text.
    assert_eq!(ids(GENERAL), ["9", "11", "10", "2"]);
    assert_eq!(ids(HELP), ["1"]);
}
