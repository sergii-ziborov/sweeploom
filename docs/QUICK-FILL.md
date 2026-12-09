# Quick fill

Quick fill types a login from the SweepLoom vault into the window in front.
It works in desktop apps (a VPN client, a database tool) and in browsers. You
press one hotkey. SweepLoom stays in the tray and uses no CPU between presses.

It is the same idea as auto-type in a password manager. Nothing is injected
into a page and nothing is read from it. SweepLoom sends keystrokes to the
window you were already in.

## Use it

1. Open the Vault screen, unlock the vault, and add a login: a name, a
   username, a password, and where it is used.
2. Click into the username field of the target window.
3. Press **Ctrl+Alt+P**.

SweepLoom types the username, Tab, then the password. The window you were in
keeps focus the whole time. If SweepLoom is hidden in the tray, it stays hidden.

If exactly one login matches the window, it is typed at once. Otherwise a small
picker opens: arrow keys move, Enter fills, Esc cancels. The picker has a search
box, **Copy password** (the clipboard is cleared after 30 seconds, only if it
still holds that password) and a **Remember for ...** box that adds a rule to the
login you picked.

If the vault is locked, the picker asks for the passphrase first.

## Which login matches

A login lists rules in **Used in**, separated by commas or spaces:

| Rule | Matches |
|---|---|
| `app:FortiClient.exe` | The program file name, or its name without `.exe` |
| `site:github.com` | That host and its subdomains, never `evilgithub.com` |
| `title:Corporate VPN` | Part of the window title |
| `github.com` | A bare rule: a site if it has a dot, else a program, else a title |

Matching ignores case. The best rule wins: site, then bare site, then program,
then title. A bare rule with a dot is never matched through the window title.
Browser sites need the [browser companion](BROWSER.md): SweepLoom reads the URL
from its last snapshot, only when a tab title matches the window title, and only
while the snapshot is fresh. A browser is typed into at once only for a site rule
and only when the snapshot is under 90 seconds old and lists that tab as the
active one. Anything else (a program or title rule, an older snapshot, no
companion) opens the picker, because a page sets its own title.
**Remember for ...** offers `site:` rules only. It never offers a whole browser.

## The typing recipe

The default is username, Tab, password. Tick **Press Enter after the password**
to add Enter. A longer recipe can be stored with the `sweeploom-vault` library
(`put_login` takes a `sequence`); the Vault screen keeps it unless you tick Enter.
The recipe language is:

```text
{USERNAME}{TAB}{PASSWORD}{ENTER}   {DELAY 500}   plain text   {{} and {}} for braces
```

Delays are in milliseconds, up to 5000.

## Settings

Settings has a **Quick fill** pane:

| Setting | Default |
|---|---|
| Quick fill hotkey | on |
| Hotkey | `Ctrl+Alt+P`. Modifiers Ctrl, Alt, Shift, Win (or Cmd). Letters, digits, F1 to F24 |
| Fill at once when exactly one login matches | on |
| Live meter in the tray while hidden | off on Windows, on on macOS |

If the hotkey is taken by another program, Settings shows the error and keeps
the old one. With the live meter off, a hidden SweepLoom does nothing at all
until you click the tray icon or press the hotkey.

## From the CLI

```text
sweeploom vault login-put <name> <username> [target...]   # password on stdin
sweeploom vault rm <name>
```

The password is read from `SWEEPLOOM_VAULT_SECRET`, a hidden prompt on a
terminal, or one line on piped stdin, the same way `put-token` reads a token.

## Safety

- Passwords are stored encrypted in the vault like tokens. They are decrypted
  only in a short worker thread, held in zeroizing memory, and typed or copied.
  They are never logged, shown in a list, or kept in the picker.
- The MCP tool `vault_token` cannot return a login password. A login is not a
  token, so the call fails before any approval is requested.
- Typing stops with an error the moment another window takes focus, the window
  handle belongs to another process, or a browser tab changes the title. It never
  types into a different window.
- Copied passwords are kept out of Windows clipboard history and cloud sync.
- A vault with logins cannot be opened by a SweepLoom older than this feature. It
  refuses instead of rewriting the records without their passwords. Update every
  copy that shares the vault folder.
- Keystrokes use `SendInput` with Unicode events, so the keyboard layout does
  not matter. Release Ctrl, Alt, Shift and Win first: SweepLoom waits up to
  three seconds for that.

## Limits

- Typing works on Windows. On macOS the hotkey opens the picker and Copy
  password works, but typing into other apps is not built yet.
- Windows blocks typing into a window that runs as administrator unless
  SweepLoom does too. Such a window is never filled at once: the picker warns
  about it and offers Copy password.
- The UAC prompt and the lock screen are on a separate desktop. Quick fill
  cannot reach them.
- The App Store edition has no Quick fill. The sandbox forbids it.
