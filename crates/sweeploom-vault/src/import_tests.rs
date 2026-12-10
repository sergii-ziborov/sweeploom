//! Import fixtures: one per source, quoting, BOM, statuses and limits.

use super::*;
use crate::crypto::KdfParams;
use crate::{create_with, logins, put_login, summaries, unlock};

const CHROME: &str = "name,url,username,password,note\r\n\
GitHub,https://github.com/login,ada,gh-pass-1,\"first, with comma\"\r\n\
Router,http://192.168.1.1,admin,admin123,\"two\nline note\"\r\n";
const FIREFOX: &str = "\"url\",\"username\",\"password\",\"httpRealm\",\"formActionOrigin\",\"guid\"\n\
\"https://www.example.com\",\"ada\",\"ff-pass\",,\"https://www.example.com\",\"{1}\"\n";
const BITWARDEN: &str = "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n\
Work,,login,Example,note here,,0,https://example.net,bob,bw-pass,JBSWY3DPEHPK3PXP\n";
const ONE_PASSWORD: &str = "Title,Url,Username,Password,OTPAuth,Favorite,Archived,Tags,Notes\n\
Mail,https://mail.example.com,ann,op-pass,,false,false,\"home,mail\",\"say \"\"hi\"\"\"\n";
const GENERIC: &str = "Account,Website,Login,Pass\nForum,https://forum.example.org,zed,gen-pass\n";

fn vault() -> (std::path::PathBuf, std::path::PathBuf, Dek) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let id = N.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("sweeploom-import-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let folder = root.join("vault");
    create_with(&folder, "test-pass-ok", KdfParams::FAST).unwrap();
    let dek = unlock(&folder, "test-pass-ok").unwrap();
    (root, folder, dek)
}

#[test]
fn every_source_is_detected_and_mapped() {
    let (source, rows) = parse_csv(CHROME.as_bytes()).unwrap();
    assert_eq!(source, CsvSource::Chrome);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "GitHub");
    assert_eq!(rows[0].notes.as_str(), "first, with comma");
    assert_eq!(rows[1].notes.as_str(), "two\nline note");
    assert_eq!((rows[0].line, rows[1].line), (2, 3));
    let (source, rows) = parse_csv(FIREFOX.as_bytes()).unwrap();
    assert_eq!(source, CsvSource::Firefox);
    assert_eq!(rows[0].title, "www.example.com", "title is the host");
    assert_eq!(rows[0].password.as_str(), "ff-pass");
    let (source, rows) = parse_csv(BITWARDEN.as_bytes()).unwrap();
    assert_eq!(source, CsvSource::Bitwarden);
    assert_eq!(rows[0].username, "bob");
    assert_eq!(rows[0].tags, ["Work"]);
    assert_eq!(
        rows[0].totp.as_deref().map(String::as_str),
        Some("JBSWY3DPEHPK3PXP")
    );
    let (source, rows) = parse_csv(ONE_PASSWORD.as_bytes()).unwrap();
    assert_eq!(source, CsvSource::OnePassword);
    assert_eq!(rows[0].tags, ["home", "mail"]);
    assert_eq!(rows[0].notes.as_str(), "say \"hi\"");
    let mut bom = b"\xEF\xBB\xBF".to_vec();
    bom.extend_from_slice(GENERIC.as_bytes());
    let (source, rows) = parse_csv(&bom).unwrap();
    let CsvSource::Generic(map) = source else {
        panic!("generic expected");
    };
    assert_eq!(
        (map.title, map.url, map.username, map.password),
        (Some(0), Some(1), Some(2), Some(3))
    );
    assert_eq!(rows[0].username, "zed");
}

#[test]
fn limits_and_bad_files_are_refused_without_values() {
    let mut big = String::from("name,url,username,password\n");
    for n in 0..10_001 {
        big.push_str(&format!("s{n},https://e.com,u,p\n"));
    }
    let error = parse_csv(big.as_bytes()).unwrap_err().to_string();
    assert!(error.contains("10000"), "{error}");
    let mut fine = String::from("name,url,username,password\n");
    for n in 0..10_000 {
        fine.push_str(&format!("s{n},https://e.com,u,p\n"));
    }
    assert_eq!(parse_csv(fine.as_bytes()).unwrap().1.len(), 10_000);
    let open = parse_csv(b"name,url,username,password\nx,\"unclosed-secret,u,p\n");
    let text = open.unwrap_err().to_string();
    assert!(
        text.contains("line 2") && !text.contains("unclosed-secret"),
        "{text}"
    );
    assert!(parse_csv(b"\xff\xfe").is_err());
    assert!(parse_csv(b"").is_err());
}

#[test]
fn statuses_find_duplicates_conflicts_and_invalid_rows() {
    let (root, folder, dek) = vault();
    let (_, rows) = parse_csv(CHROME.as_bytes()).unwrap();
    assert_eq!(import(&folder, &dek, rows, 5).unwrap(), 2);
    let again = "name,url,username,password\n\
GitHub,https://github.com/other,ada,gh-pass-1\n\
GitHub 2,https://github.com,ada,gh-pass-NEW\n\
Nothing,https://x.example,,\n\
,,someone,pw\n\
Dup,https://dup.example,u,p\n\
Dup again,https://dup.example,u,p\n";
    let (_, rows) = parse_csv(again.as_bytes()).unwrap();
    let found = classify(&folder, &dek, &rows).unwrap();
    assert_eq!(
        found,
        [
            RowStatus::Duplicate,
            RowStatus::PasswordDiffers,
            RowStatus::Invalid("no password"),
            RowStatus::Invalid("no title or website"),
            RowStatus::New,
            RowStatus::Duplicate,
        ]
    );
    assert_eq!(rows[2].line, 4, "invalid rows are reported by line");
    assert_eq!(import(&folder, &dek, rows, 6).unwrap(), 2);
    let all = summaries(&folder, &dek, 10, 365).unwrap();
    assert_eq!(all.len(), 4);
    let conflict = all.iter().find(|row| row.title == "GitHub 2").unwrap();
    assert!(conflict.tags.contains(&"imported-conflict".to_owned()));
    assert!(
        all.iter()
            .all(|row| row.tags.contains(&"imported".to_owned()))
    );
    let item = crate::item(&folder, &dek, &conflict.name).unwrap();
    assert_eq!(item.secret_changed_ms, None);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn imported_logins_work_with_quick_fill_and_totp() {
    let (root, folder, dek) = vault();
    let input = crate::LoginInput {
        username: "bob".to_owned(),
        password: Zeroizing::new("other".to_owned()),
        targets: Vec::new(),
        sequence: None,
    };
    put_login(&folder, &dek, "bob-login", &input, false).unwrap();
    let (_, rows) = parse_csv(BITWARDEN.as_bytes()).unwrap();
    assert_eq!(classify(&folder, &dek, &rows).unwrap(), [RowStatus::New]);
    assert_eq!(import(&folder, &dek, rows, 7).unwrap(), 1);
    assert_eq!(logins(&folder, &dek).unwrap().len(), 2);
    let (code, left) = crate::totp_now(&folder, &dek, "example", 59).unwrap();
    assert_eq!((code.len(), left), (6, 1));
    let _ = std::fs::remove_dir_all(root);
}
