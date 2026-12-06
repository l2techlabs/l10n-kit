//! PLAN 7.4 key-name transforms.

use l10nkit_formats::*;

fn one(p: Platform, name: &str) -> Result<String, NameError> {
    resolve_names(p, &[(name, None)]).remove(0)
}

#[test]
fn ios_json_and_web_keep_names() {
    for p in [Platform::Ios, Platform::Json, Platform::Web] {
        assert_eq!(one(p, "Welcome back, %@!").unwrap(), "Welcome back, %@!");
        assert_eq!(one(p, "settings.title").unwrap(), "settings.title");
        assert!(one(p, "").is_err());
    }
}

#[test]
fn sheet_uses_the_key_name() {
    let r = resolve_names(
        Platform::Sheet,
        &[("Welcome, %@!", Some("other")), ("", None), ("a", None)],
    );
    assert_eq!(r[0].as_deref(), Ok("Welcome, %@!"));
    assert_eq!(r[1].as_deref(), Ok(""));
    assert_eq!(r[2].as_deref(), Ok("a"));
}

#[test]
fn android_and_kmp_snake_case() {
    for p in [Platform::Android, Platform::Kmp] {
        assert_eq!(one(p, "welcomeBack").unwrap(), "welcome_back");
        assert_eq!(one(p, "Welcome Back!").unwrap(), "welcome_back");
        assert_eq!(one(p, "settings.title").unwrap(), "settings_title");
        assert_eq!(one(p, "HTMLParser2Count").unwrap(), "html_parser2_count");
        assert_eq!(one(p, "already_snake").unwrap(), "already_snake");
        assert_eq!(one(p, "%lld files").unwrap(), "lld_files");
        assert!(matches!(one(p, "2fa_code"), Err(NameError::Invalid(_))));
        assert!(matches!(one(p, "émile"), Err(NameError::Invalid(_))));
        assert!(matches!(one(p, "🎉"), Err(NameError::Invalid(_))));
        assert!(matches!(one(p, "class"), Err(NameError::Invalid(_))));
    }
}

#[test]
fn flutter_lower_camel_case() {
    let p = Platform::Flutter;
    assert_eq!(one(p, "welcome_back").unwrap(), "welcomeBack");
    assert_eq!(one(p, "Welcome Back!").unwrap(), "welcomeBack");
    assert_eq!(one(p, "settings.title").unwrap(), "settingsTitle");
    assert_eq!(one(p, "appTitle").unwrap(), "appTitle");
    assert!(matches!(one(p, "3d_view"), Err(NameError::Invalid(_))));
    assert!(matches!(one(p, "switch"), Err(NameError::Invalid(_))));
}

#[test]
fn override_wins_and_is_validated() {
    let r = resolve_names(
        Platform::Android,
        &[
            ("Welcome", Some("hello_screen_title")),
            ("x", Some("not valid")),
        ],
    );
    assert_eq!(r[0].as_deref(), Ok("hello_screen_title"));
    assert!(matches!(r[1], Err(NameError::Invalid(_))));
    let r = resolve_names(Platform::Ios, &[("Welcome", Some("welcome.title"))]);
    assert_eq!(r[0].as_deref(), Ok("welcome.title"));
}

#[test]
fn collisions_fail_every_key_involved() {
    let r = resolve_names(
        Platform::Android,
        &[
            ("welcomeBack", None),
            ("welcome_back", None),
            ("Welcome Back", None),
            ("other", None),
        ],
    );
    assert!(
        r[..3]
            .iter()
            .all(|x| matches!(x, Err(NameError::Collision(n)) if n == "welcome_back"))
    );
    assert_eq!(r[3].as_deref(), Ok("other"));
    // An override can collide too.
    let r = resolve_names(Platform::Flutter, &[("a_b", None), ("zzz", Some("aB"))]);
    assert!(r.iter().all(|x| x.is_err()));
    // iOS collisions only on exact duplicates.
    let r = resolve_names(Platform::Ios, &[("A", None), ("a", None)]);
    assert!(r.iter().all(|x| x.is_ok()));
}

#[test]
fn import_records_original_names_when_transform_differs() {
    let xml = "<resources><string name=\"welcomeBack\">Hi</string><string name=\"ok_name\">x</string></resources>";
    let r = import(
        Platform::Android,
        &[InFile {
            path: "values/strings.xml".into(),
            bytes: xml.as_bytes().to_vec(),
        }],
        &ImportOptions {
            source_locale: Some("en".into()),
        },
    )
    .unwrap();
    let e = &r.catalogs[0].entries;
    assert_eq!(
        e[0].names.get(&Platform::Android).map(String::as_str),
        Some("welcomeBack")
    );
    assert!(e[1].names.is_empty());
}

#[test]
fn missing_source_locale_is_an_error() {
    let files = [InFile {
        path: "res/values/strings.xml".into(),
        bytes: b"<resources/>".to_vec(),
    }];
    assert!(matches!(
        import(Platform::Android, &files, &ImportOptions::default()),
        Err(FormatError::MissingSourceLocale(_))
    ));
}
