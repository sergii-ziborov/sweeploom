//! A demo profile for tests and screenshots.

use super::Places;

impl Places {
    /// A Windows demo profile under `C:\Users\demo` for tests and fixtures.
    pub(crate) fn demo() -> Self {
        let home = r"c:\users\demo".to_owned();
        let local = format!(r"{home}\appdata\local");
        let docs = format!(r"{home}\onedrive - org\documents");
        Self {
            windows: true,
            temp: vec![format!(r"{local}\temp")],
            downloads: Some(format!(r"{home}\downloads")),
            roaming: Some(format!(r"{home}\appdata\roaming")),
            program_data: Some(r"c:\programdata".to_owned()),
            system_root: Some(r"c:\windows".to_owned()),
            program_files: vec![
                r"c:\program files".to_owned(),
                r"c:\program files (x86)".to_owned(),
            ],
            docs: vec![
                docs,
                format!(r"{home}\desktop"),
                format!(r"{home}\pictures"),
            ],
            caches: vec![format!(r"{local}\microsoft\windows\inetcache")],
            local: Some(local),
            support: None,
            removable: Vec::new(),
            home,
        }
    }
}
