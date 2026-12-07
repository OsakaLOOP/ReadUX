use super::DictionaryEngine;
use crate::dictionary::bundle::{BASE_SCHEMA, SEARCH_SCHEMA};
use crate::dictionary::target_source::normalize_reading;
use flate2::{write::ZlibEncoder, Compression};
use rusqlite::{params, Connection};
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

fn create_reading_database(path: &Path, source_name: &str, reading: &str) {
    let connection = Connection::open(path).unwrap();
    connection.execute_batch(BASE_SCHEMA).unwrap();
    connection
        .execute(
            "INSERT INTO metadata VALUES(1, 4, 1, ?1, 'test', 1, 0, 2)",
            [source_name],
        )
        .unwrap();
    let definition = format!("<p><hy>私</hy>{source_name}の私</p>");
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(definition.as_bytes()).unwrap();
    let compressed = encoder.finish().unwrap();
    connection
        .execute(
            "INSERT INTO definition_blocks VALUES(1, ?1, ?2)",
            params![definition.len(), compressed],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO entries VALUES(1, ?1, 1, 0, ?2)",
            params![format!("{reading}【私】"), definition.len()],
        )
        .unwrap();
    connection
        .execute("INSERT INTO entry_keys VALUES(1, 0, '私', '私', 0)", [])
        .unwrap();
    connection
        .execute(
            "INSERT INTO entry_keys VALUES(1, 1, ?1, ?2, 0)",
            params![normalize_reading(reading), reading],
        )
        .unwrap();
    connection.execute_batch(SEARCH_SCHEMA).unwrap();
}

#[test]
fn matrix_entries_and_availability_share_the_requested_reading() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!("readux-matrix-reading-{nonce}"));
    std::fs::create_dir_all(&directory).unwrap();
    create_reading_database(&directory.join("compatible.sqlite"), "兼容大辞林", "わたし");
    create_reading_database(&directory.join("conflict.sqlite"), "冲突大辞林", "わたくし");

    let engine = DictionaryEngine::new(&directory).unwrap();
    let lookup = engine.lookup_matrix_profiled(
        "わたし",
        Some("わたし"),
        Some("ワタシ"),
        None,
        Some("私"),
        &["冲突大辞林".to_string(), "兼容大辞林".to_string()],
    );
    let form = lookup
        .forms
        .iter()
        .find(|form| form.display_form == "私")
        .unwrap_or_else(|| {
            panic!(
                "forms={:?}, entries={:?}",
                lookup.forms,
                lookup
                    .entries
                    .iter()
                    .map(|entry| (&entry.dict_name, &entry.headword, &entry.reading))
                    .collect::<Vec<_>>()
            )
        });

    assert_eq!(form.readings, vec!["わたし"]);
    assert!(!form.dictionaries[0].available);
    assert!(form.dictionaries[1].available);
    assert!(lookup.forms.iter().all(|form| {
        form.dictionaries
            .iter()
            .any(|dictionary| dictionary.available)
    }));
    assert_eq!(lookup.entries.len(), 1);
    assert_eq!(lookup.entries[0].dict_name, "兼容大辞林");
    assert_eq!(lookup.entries[0].reading.as_deref(), Some("わたし"));

    drop(engine);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn structured_forms_readings_aliases_and_variants_resolve() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!("readux-dictionary-{nonce}"));
    std::fs::create_dir_all(&directory).unwrap();
    let database = directory.join("test.sqlite");
    let connection = Connection::open(&database).unwrap();
    connection.execute_batch(BASE_SCHEMA).unwrap();
    connection
        .execute(
            "INSERT INTO metadata VALUES(1, 4, 1, '三省堂Super大辞林3.1', 'test', 7, 2, 7)",
            [],
        )
        .unwrap();
    let entries = [
        (1, "けいさつしょ【警察署】", "<p>警察署释义</p>"),
        (2, "つなぐ【繫ぐ】", "<p>繫ぐ释义</p>"),
        (3, "いる", "<p>☞ <a href=\"entry://いる【入る】\">いる【入る】</a><br>☞ <a href=\"entry://いる【居る】\">いる【居る】</a></p>"),
        (4, "いる【入る】", "<p><span class=\"bss\">いる</span> 入る释义</p>"),
        (5, "こ【子】", "<p><span class=\"bss\">こ</span>【<hy>子</hy>】<br><div><div class=\"no\">①</div><div class=\"lefta\">子供。⇔<a href=\"entry://親\">親</a>・<a href=\"entry://祖\">祖</a>。</div></div></p>"),
        (6, "ダサい", "<p>野暮ったい。</p>"),
        (7, "ださい【駄才】", "<p>才能がないこと。</p>"),
        (8, "こうこうせい【向光性】", "<p>向光性释义</p>"),
    ];
    for (id, headword, definition) in entries {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
        encoder.write_all(definition.as_bytes()).unwrap();
        let compressed = encoder.finish().unwrap();
        connection
            .execute(
                "INSERT INTO definition_blocks VALUES(?1, ?2, ?3)",
                params![id, definition.len(), compressed],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO entries VALUES(?1, ?2, ?1, 0, ?3)",
                params![id, headword, definition.len()],
            )
            .unwrap();
    }
    connection
        .execute(
            "INSERT INTO aliases VALUES('けいさつしょ', NULL, 'けいさつしょ【警察署】')",
            [],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO aliases VALUES('ダサい', NULL, 'ださい【駄才】')",
            [],
        )
        .unwrap();
    let keys = [
        (1, 0, "警察署", None, 0),
        (1, 1, "ケイサツショ", Some("けいさつしょ"), 0),
        (2, 0, "繫ぐ", None, 0),
        (2, 1, "ツナグ", Some("つなぐ"), 0),
        (3, 0, "いる", None, 0),
        (3, 1, "イル", Some("いる"), 0),
        (4, 0, "入る", None, 0),
        (4, 1, "イル", Some("いる"), 0),
        (5, 0, "子", None, 0),
        (5, 1, "コ", Some("こ"), 0),
        (6, 0, "ダサい", None, 0),
        (6, 1, "ダサイ", Some("ださい"), 0),
        (7, 0, "駄才", None, 0),
        (7, 1, "ダサイ", Some("ださい"), 0),
        (8, 0, "向光性", None, 0),
        (8, 1, "コウコウセイ", Some("こうこうせい"), 0),
    ];
    for key in keys {
        connection
            .execute(
                "INSERT INTO entry_keys VALUES(?1, ?2, ?3, ?4, ?5)",
                params![key.0, key.1, key.2, key.3, key.4],
            )
            .unwrap();
    }
    connection.execute_batch(SEARCH_SCHEMA).unwrap();
    drop(connection);

    let engine = DictionaryEngine::new(&directory).unwrap();
    let kanji = engine.lookup("警察署", Some("ケイサツショ"));
    assert_eq!(kanji.len(), 1);
    assert_eq!(kanji[0].headword, "警察署");
    assert!(kanji[0].definition_html.contains("警察署释义"));

    let kana = engine.lookup("けいさつしょ", None);
    assert_eq!(kana.len(), 1);
    assert_eq!(kana[0].headword, "警察署");

    let variant = engine.lookup("繋ぐ", Some("ツナガ"));
    assert_eq!(variant.len(), 1);
    assert_eq!(variant[0].headword, "繫ぐ");
    assert!(engine.contains_exact("繋ぐ"));

    let navigation = engine.lookup("いる", None);
    assert!(navigation.iter().any(|entry| entry.links.len() == 2));
    assert!(navigation
        .iter()
        .flat_map(|entry| &entry.links)
        .all(|link| link.relation == "candidate"));

    let kana_definition = engine.lookup("こ", None);
    assert!(kana_definition
        .iter()
        .any(|entry| entry.definition_html.contains("子供")));
    assert!(
        kana_definition
            .iter()
            .flat_map(|entry| &entry.links)
            .all(|link| link.relation == "related"),
        "entries={:?}",
        kana_definition
            .iter()
            .map(|entry| (&entry.headword, &entry.reading, &entry.links))
            .collect::<Vec<_>>()
    );
    assert!(kana_definition
        .iter()
        .flat_map(|entry| &entry.senses)
        .flat_map(|sense| &sense.relations)
        .all(|link| link.relation == "antonym"));

    let colloquial = engine.lookup("だっせえ", None);
    assert_eq!(colloquial.len(), 1);
    assert_eq!(colloquial[0].headword, "ダサい");

    let exact_with_alias = engine.lookup("ダサい", Some("ダサイ"));
    assert!(exact_with_alias
        .iter()
        .any(|entry| entry.headword == "ダサい"));
    assert!(exact_with_alias
        .iter()
        .any(|entry| entry.headword == "駄才"));

    assert!(engine.lookup("高校生", Some("コウコウセイ")).is_empty());
    assert!(engine
        .lookup("こうこうせい", None)
        .iter()
        .any(|entry| entry.headword == "向光性"));

    drop(engine);
    std::fs::remove_dir_all(directory).unwrap();
}
