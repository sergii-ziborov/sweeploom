//! The people of the made-up machine: who runs when, and the noise that moves them.

use sweeploom_core::ProcessSafetyClass;

/// Same input, same number in `[0, 1)`.
pub(crate) fn noise(a: u64, b: u64) -> f32 {
    let mut x = 7 ^ a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ b.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    (x % 10_000) as f32 / 10_000.0
}

/// One process of the story: alive for `from <= off < to` seconds before now.
pub(crate) struct Role {
    pub(crate) pid: u32,
    pub(crate) parent: Option<u32>,
    pub(crate) name: &'static str,
    pub(crate) command: &'static [&'static str],
    pub(crate) cwd: &'static str,
    pub(crate) from: i64,
    pub(crate) to: i64,
    pub(crate) cpu: f32,
    pub(crate) rss_mb: u64,
    pub(crate) class: ProcessSafetyClass,
}

const VITE: &str = "C:\\proj\\web\\node_modules\\vite\\bin\\vite.js";

fn role(pid: u32, name: &'static str, from: i64, to: i64) -> Role {
    Role {
        pid,
        parent: None,
        name,
        command: &[],
        cwd: "C:\\proj",
        from,
        to,
        cpu: 2.0,
        rss_mb: 120,
        class: ProcessSafetyClass::DeveloperTool,
    }
}

pub(crate) fn story() -> Vec<Role> {
    let web = "C:\\proj\\web";
    let mut all = vec![
        Role {
            command: &["cargo.exe", "build"],
            cwd: "C:\\proj\\core",
            ..role(9000, "cargo.exe", -450, -400)
        },
        Role {
            class: ProcessSafetyClass::Agent,
            ..role(9500, "claude.exe", -590, 1)
        },
        Role {
            command: &["node.exe", VITE, "--port", "5173"],
            cwd: web,
            rss_mb: 220,
            ..role(9200, "node.exe", -305, -60)
        },
        Role {
            parent: Some(9200),
            cwd: web,
            ..role(9201, "esbuild.exe", -305, -60)
        },
        Role {
            command: &["node.exe", "C:\\npm\\bin\\npm-cli.js", "install"],
            ..role(9300, "node.exe", -230, -160)
        },
        Role {
            command: &["powershell.exe", "-EncodedCommand", "<redacted>"],
            class: ProcessSafetyClass::UserApp,
            ..role(9400, "powershell.exe", -140, -125)
        },
        // Running now but not in any moment of the story: what "live" has that the past lacks.
        Role {
            command: &["uvicorn", "app:main"],
            ..role(9600, "uvicorn", -20, 1)
        },
    ];
    for k in 0..40_u32 {
        let from = -450 + i64::from(k) * 5 / 4;
        let rustc = role(9100 + k, "rustc.exe", from, from + 8);
        all.push(Role {
            parent: Some(9000),
            cpu: 90.0,
            rss_mb: 600,
            cwd: "C:\\proj\\core",
            ..rustc
        });
    }
    all
}
