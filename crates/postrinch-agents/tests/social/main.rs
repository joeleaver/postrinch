//! An agent's Social calls over a real loopback connection: what it sees of
//! the social accounts it was given, and of no others, with what strangers
//! wrote under `untrusted`.

#[path = "../support/ink.rs"]
mod ink;
mod untrusted;
mod world;
mod writes;

use postrinch_agents::{Call, Chosen, Reach, SocialCall};
use serde_json::Value;

use postrinch_commands::HOME;
use world::{ADA, CARL, CARL_CHANNEL, DM, GENERAL, World};

fn social(world: &World, call: SocialCall) -> Result<Value, String> {
    world.client.call(&Call::Social(call))
}

fn ids(messages: &Value) -> Vec<&str> {
    messages
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["message"].as_str().unwrap())
        .collect()
}

#[test]
fn an_agent_reads_streams_threads_and_messages() {
    let w = World::new(Reach::Every);
    w.chat(GENERAL, "m1", 1_000, None, "Pushed round two.");
    w.chat(GENERAL, "m2", 2_000, Some("m1"), "Looks good to me.");
    w.article(
        GENERAL,
        "a1",
        3_000,
        "Membership pointers",
        "# Why\nA fresh device…",
    );
    w.chat(DM, "d1", 4_000, None, "Can you send the config?");

    let accounts = social(&w, SocialCall::Accounts).unwrap();
    let actors: Vec<_> = accounts
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["account"].clone())
        .collect();
    assert_eq!(actors, [ADA, CARL]);
    assert_eq!(accounts[0]["display_name"], "Ada");

    let places = social(&w, SocialCall::Places).unwrap();
    let general = places
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["place"] == GENERAL)
        .unwrap();
    assert_eq!(general["kind"], "channel");
    assert_eq!(general["untrusted"]["name"], "general");
    assert_eq!(general["unread"], 3);

    // A place's threads: what begins each, newest first, in pages.
    let page = social(
        &w,
        SocialCall::Page {
            view: None,
            account: Some(ADA.into()),
            place: Some(GENERAL.into()),
            before: None,
            limit: 1,
        },
    )
    .unwrap();
    assert_eq!(ids(&page["messages"]), ["a1"]);
    let article = &page["messages"][0];
    assert_eq!(article["kind"], "article");
    assert_eq!(article["untrusted"]["title"], "Membership pointers");
    assert_eq!(article["untrusted"]["author"], world::BOB);
    assert_eq!(article["untrusted"]["format"], "text/markdown");
    assert!(article.get("author").is_none(), "only under untrusted");
    let older = page["older"].as_str().unwrap().to_owned();
    let next = social(
        &w,
        SocialCall::Page {
            view: None,
            account: Some(ADA.into()),
            place: Some(GENERAL.into()),
            before: Some(older),
            limit: 10,
        },
    )
    .unwrap();
    assert_eq!(ids(&next["messages"]), ["m1"]);
    assert_eq!(next["messages"][0]["replies"], 1);
    assert_eq!(next["older"], Value::Null);

    let thread = social(
        &w,
        SocialCall::Thread {
            account: ADA.into(),
            place: GENERAL.into(),
            message: "m2".into(),
        },
    )
    .unwrap();
    assert_eq!(thread["root"]["message"], "m1");
    assert_eq!(ids(&thread["replies"]), ["m2"]);
    assert_eq!(thread["replies"][0]["reply_to"], "m1");
    assert_eq!(
        thread["replies"][0]["untrusted"]["body"],
        "Looks good to me."
    );

    // Private messages, and a view by its name.
    let conversations = social(&w, SocialCall::Conversations).unwrap();
    assert_eq!(conversations[0]["place"], DM);
    assert_eq!(
        conversations[0]["last"]["untrusted"]["text"],
        "Can you send the config?"
    );
    let messages = social(
        &w,
        SocialCall::Page {
            view: Some("messages".into()),
            account: None,
            place: None,
            before: None,
            limit: 10,
        },
    )
    .unwrap();
    assert_eq!(ids(&messages["messages"]), ["d1"]);

    let views = social(&w, SocialCall::Views).unwrap();
    let home = views
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["view"] == "home")
        .unwrap();
    assert_eq!(home["built_in"], "home");

    let found = social(
        &w,
        SocialCall::Search {
            query: "config".into(),
            limit: 10,
        },
    )
    .unwrap();
    assert_eq!(ids(&found["messages"]), ["d1"]);
}

#[test]
fn an_agent_sees_only_the_social_accounts_it_was_given() {
    // Given Ada's mail account of the same address, and Carl's social one.
    let w = World::new(Reach::Only(Chosen {
        mail: vec![postrinch_model::EmailAddress::parse(ADA).unwrap()],
        social: vec![CARL.to_ascii_uppercase()],
    }));
    w.chat(GENERAL, "m1", 1_000, None, "Ada's channel");

    let accounts = social(&w, SocialCall::Accounts).unwrap();
    assert_eq!(accounts.as_array().unwrap().len(), 1);
    assert_eq!(accounts[0]["account"], CARL);
    let places = social(&w, SocialCall::Places).unwrap();
    let names: Vec<_> = places
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["place"].clone())
        .collect();
    assert_eq!(names, [CARL_CHANNEL]);

    // Ada's places answer as places of no account at all.
    let unknown = |account: &str| {
        social(
            &w,
            SocialCall::Thread {
                account: account.into(),
                place: GENERAL.into(),
                message: "m1".into(),
            },
        )
        .unwrap_err()
        .replace(account, "<account>")
    };
    assert_eq!(unknown(ADA), unknown("nobody@nowhere.example"));
    let page = |account: &str| {
        social(
            &w,
            SocialCall::Page {
                view: None,
                account: Some(account.into()),
                place: Some(GENERAL.into()),
                before: None,
                limit: 10,
            },
        )
        .unwrap_err()
        .replace(account, "<account>")
    };
    assert_eq!(page(ADA), page("nobody@nowhere.example"));
    let conversations = social(&w, SocialCall::Conversations).unwrap();
    assert_eq!(conversations, serde_json::json!([]), "Ada's are hidden");

    // The person's own view of Ada's channel is not there for it.
    let mut adas = w.commands.social_view(HOME).unwrap().view;
    adas.id = String::new();
    adas.name = "Ada's".into();
    adas.places = vec![postrinch_store::PlaceRef {
        account: ADA.into(),
        id: GENERAL.into(),
    }];
    let adas = w.commands.save_social_view(&adas).unwrap();
    let views = social(&w, SocialCall::Views).unwrap();
    assert!(
        views
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v["view"] != adas.id.as_str()),
        "{views}"
    );
    let found = social(
        &w,
        SocialCall::Search {
            query: "channel".into(),
            limit: 10,
        },
    )
    .unwrap();
    assert!(ids(&found["messages"]).is_empty(), "{found}");
}

#[test]
fn names_strangers_chose_are_plain_text() {
    let w = World::new(Reach::Every);
    w.rename(GENERAL, "gen\u{202E}eral\u{7}");
    let places = social(&w, SocialCall::Places).unwrap();
    let general = places
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["place"] == GENERAL)
        .unwrap();
    assert_eq!(general["untrusted"]["name"], "general\u{FFFD}");
}

#[test]
fn a_page_needs_a_view_or_a_whole_place() {
    let w = World::new(Reach::Every);
    let page = |view: Option<&str>, place: Option<&str>, before: Option<&str>| {
        social(
            &w,
            SocialCall::Page {
                view: view.map(str::to_owned),
                account: None,
                place: place.map(str::to_owned),
                before: before.map(str::to_owned),
                limit: 5,
            },
        )
    };
    assert!(page(None, None, None).unwrap_err().contains("view"));
    assert!(
        page(None, Some(GENERAL), None)
            .unwrap_err()
            .contains("together")
    );
    assert!(
        page(Some("No such"), None, None)
            .unwrap_err()
            .contains("No such")
    );
    assert!(
        page(Some("home"), None, Some("x!"))
            .unwrap_err()
            .contains("older")
    );
}
