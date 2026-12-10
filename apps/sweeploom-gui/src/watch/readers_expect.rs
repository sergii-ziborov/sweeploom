//! Who may hold a sensitive file open: the expected-reader map (W.3), and
//! how install and build scripts are told apart from the user's own code.

use super::super::allow::group;
use super::super::procs::Proc;
use super::{Class, Cred};

/// Package-manager code that runs installs, and the global prefixes where
/// the user's own command-line tools live; never an install script itself.
const MANAGERS: &[&str] = &[
    "node_modules/npm/",
    "node_modules/pnpm/",
    "node_modules/yarn/",
    "node_modules/corepack/",
    "node_modules/.bin/",
    "site-packages/pip/",
    "roaming/npm/node_modules/",
    "lib/node_modules/",
    ".bun/install/global/node_modules/",
    "pnpm/global/",
];
/// Where downloaded package code lives.
const PACKAGES: &[&str] = &[
    "node_modules/",
    "site-packages/",
    "dist-packages/",
    ".cargo/registry/src/",
    "_npx/",
];

/// The process runs code from a package folder (an install or build script):
/// its command line, exe or working directory points there.
pub(crate) fn package_code(proc: &Proc) -> bool {
    let exe = proc.exe_c.as_deref().unwrap_or("");
    let cwd = proc.cwd_c.as_deref().unwrap_or("");
    let mut text = format!("{} {exe}/ {cwd}/", proc.cmd_l).replace('\\', "/");
    for dir in MANAGERS {
        text = text.replace(dir, " ");
    }
    // Global packages beside the interpreter (nvm, the Node.js installer).
    let sep = if exe.contains('\\') { '\\' } else { '/' };
    let home = super::super::places::parent(exe, sep).replace('\\', "/");
    if !home.is_empty() {
        text = text.replace(&format!("{home}/node_modules/"), " ");
    }
    PACKAGES.iter().any(|dir| text.contains(dir))
}
/// Holders of one credential file that are expected, by name, when verified.
fn cred_readers(cred: Cred) -> &'static [&'static str] {
    match cred {
        Cred::Aws => &["aws", "terraform", "sam"],
        Cred::Azure => &["az"],
        Cred::Gcloud => &["gcloud"],
        Cred::Kube => &[
            "kubectl",
            "helm",
            "k9s",
            "lens",
            "openlens",
            "headlamp",
            "rancher desktop",
            "minikube",
            "kind",
            "k3d",
            "kubelogin",
            "kubectx",
            "kubens",
            "kustomize",
            "argocd",
            "skaffold",
            "tilt",
            "stern",
            "terraform",
            "pulumi",
            "docker desktop",
            "com.docker.backend",
        ],
        Cred::Docker => &[
            "docker",
            "com.docker.backend",
            "com.docker.build",
            "docker desktop",
        ],
        Cred::Git => &["git", "git-credential-manager", "git-credential-store"],
        Cred::Netrc => &["git", "curl"],
        Cred::Npmrc => &["node", "npm", "pnpm", "yarn", "bun"],
    }
}

/// `gcloud` runs as the Cloud SDK's bundled Python (`gcloud.cmd` is a script,
/// so no process is named `gcloud` on Windows).
fn gcloud_python(proc: &Proc) -> bool {
    matches!(proc.norm.as_str(), "python" | "python3" | "pythonw")
        && proc
            .exe_c
            .as_deref()
            .is_some_and(|exe| exe.replace('\\', "/").contains("/google/cloud sdk/"))
}

/// A verified interpreter, or one inside a project's virtual environment.
pub(crate) fn interpreter(proc: &Proc) -> bool {
    const NAMES: &[&str] = &[
        "node", "python", "python3", "pythonw", "ruby", "java", "dotnet", "deno", "bun",
    ];
    proc.is(group::INTERPRETER)
        || (proc.dev_path && proc.readable() && NAMES.contains(&proc.norm.as_str()))
}

/// The holder is expected for this class.
pub(crate) fn expected(class: Class, proc: &Proc) -> bool {
    let verified = matches!(proc.ident, super::super::allow::Identity::Verified(_));
    match class {
        // Only browsers and sync clients. A vendor folder in a path proves nothing:
        // the user can write to most of them.
        Class::BrowserStore { .. } => proc.is(group::BROWSER | group::SYNC_BACKUP),
        Class::SshKey => proc.is(group::SSH_TOOL | group::PASSWORD_MANAGER | group::SYNC_BACKUP),
        Class::CloudCreds(cred) => {
            (verified && cred_readers(cred).contains(&proc.norm.as_str()))
                || (cred == Cred::Git && verified && proc.norm.starts_with("git-credential-"))
                || (cred == Cred::Gcloud && verified && gcloud_python(proc))
                || proc.is(group::SYNC_BACKUP)
                || (interpreter(proc) && !package_code(proc))
        }
        Class::PasswordDb { own: true } => proc.is(group::SYNC_BACKUP),
        Class::PasswordDb { own: false } => proc.is(group::PASSWORD_MANAGER | group::SYNC_BACKUP),
        Class::Wallet { extension } => {
            proc.is(group::WALLET | group::SYNC_BACKUP) || (extension && proc.is(group::BROWSER))
        }
    }
}
