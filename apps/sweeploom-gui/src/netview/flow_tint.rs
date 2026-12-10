//! Row tints, after Wireshark's default coloring rules.

use eframe::egui::{Color32, Ui};
use sweeploom_core::{NetProto, NetState};

use crate::theme::{self, Tone};

/// Why a row is colored. The first matching rule wins, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tint {
    /// The row under the keyboard cursor or the mouse selection.
    Selected,
    /// Gone from the sockets table, kept for five minutes.
    Closed,
    /// Either address is loopback.
    Loopback,
    /// Connecting or closing.
    Closing,
    /// Waiting for connections.
    Listening,
    /// DNS, DoT or mDNS.
    Dns,
    /// UDP, QUIC included.
    Udp,
    /// HTTP or HTTPS over TCP.
    Web,
    /// Any other established TCP.
    Tcp,
    /// Nothing worth coloring.
    Plain,
}

/// What the rules look at.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TintInput {
    /// The row is selected.
    pub selected: bool,
    /// The flow closed.
    pub closed: bool,
    /// Either address is loopback.
    pub loopback: bool,
    /// Protocol.
    pub proto: NetProto,
    /// State.
    pub state: NetState,
    /// Local port.
    pub local_port: u16,
    /// Remote port.
    pub remote_port: Option<u16>,
}

/// Apply the nine rules.
#[must_use]
pub(crate) fn classify(input: &TintInput) -> Tint {
    let ports = [Some(input.local_port), input.remote_port];
    let has = |wanted: &[u16]| ports.iter().flatten().any(|port| wanted.contains(port));
    if input.selected {
        Tint::Selected
    } else if input.closed || input.state == NetState::Closed {
        Tint::Closed
    } else if input.loopback {
        Tint::Loopback
    } else if matches!(
        input.state,
        NetState::SynSent
            | NetState::SynReceived
            | NetState::FinWait1
            | NetState::FinWait2
            | NetState::Closing
            | NetState::LastAck
            | NetState::TimeWait
            | NetState::CloseWait
    ) {
        Tint::Closing
    } else if input.state == NetState::Listen {
        Tint::Listening
    } else if input
        .remote_port
        .is_some_and(|port| matches!(port, 53 | 853 | 5353))
    {
        Tint::Dns
    } else if input.proto == NetProto::Udp {
        Tint::Udp
    } else if has(&[80, 443, 8080, 8443]) {
        Tint::Web
    } else if input.state == NetState::Established {
        Tint::Tcp
    } else {
        Tint::Plain
    }
}

/// Blend strength of a tint over the card: 0.12 light, 0.16 dark, 0.20 cyber.
#[must_use]
pub(crate) fn strength(ui: &Ui) -> f32 {
    if theme::is_cyber() {
        0.20
    } else if ui.visuals().dark_mode {
        0.16
    } else {
        0.12
    }
}

fn base(ui: &Ui, tint: Tint) -> Option<(Color32, f32)> {
    let a = strength(ui);
    Some(match tint {
        // Ink on card: a neutral lift that no hue tint resembles, in both themes.
        Tint::Selected => (ui.visuals().text_color(), a * 1.5),
        Tint::Closed | Tint::Plain => return None,
        Tint::Loopback => (theme::inset(ui), a),
        Tint::Closing => (theme::series_rest(ui), a),
        Tint::Listening => (theme::tone(ui, Tone::Caution), a),
        Tint::Dns => (theme::tone(ui, Tone::Info), a * 1.4),
        Tint::Udp => (theme::tone(ui, Tone::Info), a),
        Tint::Web => (theme::tone(ui, Tone::Ok), a),
        Tint::Tcp => (theme::series(ui, 6), a),
    })
}

/// Cell background for a tint. Hovering adds 0.06 to the blend.
#[must_use]
pub(crate) fn fill(ui: &Ui, tint: Tint, hovered: bool) -> Color32 {
    let card = theme::card_fill(ui);
    match base(ui, tint) {
        Some((color, a)) => {
            theme::lerp(card, color, (a + if hovered { 0.06 } else { 0.0 }).min(0.9))
        }
        None if hovered => theme::lerp(card, theme::inset(ui), 0.7),
        None => Color32::TRANSPARENT,
    }
}

/// Opaque color of a tint, for the state strip. `None` draws nothing.
#[must_use]
pub(crate) fn solid(ui: &Ui, tint: Tint) -> Option<Color32> {
    let card = theme::card_fill(ui);
    base(ui, tint).map(|(color, a)| theme::lerp(card, color, (a * 4.0).clamp(0.3, 0.9)))
}

/// Text tone of a row: closed flows are muted.
#[must_use]
pub(crate) fn ink(ui: &Ui, closed: bool) -> Color32 {
    if closed {
        theme::muted(ui)
    } else {
        ui.visuals().text_color()
    }
}

/// Swatches of rules 3 to 9 with their legend names.
#[must_use]
pub(crate) fn legend(ui: &Ui) -> Vec<(Color32, &'static str)> {
    let card = theme::card_fill(ui);
    [
        (Tint::Loopback, "Loopback"),
        (Tint::Closing, "Connecting or closing"),
        (Tint::Listening, "Listening"),
        (Tint::Dns, "DNS"),
        (Tint::Udp, "UDP and QUIC"),
        (Tint::Web, "HTTP and HTTPS"),
        (Tint::Tcp, "Other TCP"),
    ]
    .into_iter()
    .map(|(tint, name)| {
        let color = base(ui, tint).map_or(card, |(color, a)| {
            theme::lerp(card, color, (a * 2.0).min(0.9))
        });
        (color, name)
    })
    .collect()
}

/// Short state name for the State column.
#[must_use]
pub(crate) fn state_label(state: NetState) -> &'static str {
    match state {
        NetState::Listen => "LISTEN",
        NetState::SynSent => "SYN_SENT",
        NetState::SynReceived => "SYN_RECV",
        NetState::Established => "ESTAB",
        NetState::FinWait1 => "FIN_WAIT1",
        NetState::FinWait2 => "FIN_WAIT2",
        NetState::CloseWait => "CLOSE_WAIT",
        NetState::Closing => "CLOSING",
        NetState::LastAck => "LAST_ACK",
        NetState::TimeWait => "TIME_WAIT",
        NetState::Closed => "closed",
        NetState::Bound => "bound",
        NetState::Unknown => "unknown",
    }
}

/// Pill tone: Ok for ESTABLISHED, Caution for LISTEN, Warn for CLOSE_WAIT held
/// longer than a minute, Muted for the rest.
#[must_use]
pub(crate) fn state_tone(state: NetState, held_secs: u64) -> Tone {
    match state {
        NetState::Established => Tone::Ok,
        NetState::Listen => Tone::Caution,
        NetState::CloseWait if held_secs > 60 => Tone::Warn,
        NetState::Bound => Tone::Info,
        _ => Tone::Muted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(proto: NetProto, state: NetState, local: u16, remote: Option<u16>) -> TintInput {
        TintInput {
            selected: false,
            closed: false,
            loopback: false,
            proto,
            state,
            local_port: local,
            remote_port: remote,
        }
    }

    #[test]
    fn the_rules_apply_in_order() {
        let tcp = |state, remote| input(NetProto::Tcp, state, 51000, Some(remote));
        assert_eq!(classify(&tcp(NetState::Established, 443)), Tint::Web);
        assert_eq!(classify(&tcp(NetState::Established, 9000)), Tint::Tcp);
        assert_eq!(classify(&tcp(NetState::TimeWait, 443)), Tint::Closing);
        assert_eq!(classify(&tcp(NetState::Established, 853)), Tint::Dns);
        assert_eq!(
            classify(&input(NetProto::Udp, NetState::Bound, 5353, None)),
            Tint::Udp
        );
        assert_eq!(
            classify(&input(NetProto::Udp, NetState::Bound, 5000, Some(443))),
            Tint::Udp
        );
        assert_eq!(
            classify(&input(NetProto::Tcp, NetState::Listen, 8080, None)),
            Tint::Listening
        );
        let mut web_local = tcp(NetState::Established, 51234);
        web_local.local_port = 8080;
        assert_eq!(classify(&web_local), Tint::Web);
    }

    #[test]
    fn loopback_established_is_neutral_and_closed_beats_loopback() {
        let mut item = input(NetProto::Tcp, NetState::Established, 51000, Some(443));
        item.loopback = true;
        assert_eq!(classify(&item), Tint::Loopback);
        item.closed = true;
        assert_eq!(classify(&item), Tint::Closed);
    }

    #[test]
    fn selection_wins_even_when_closed() {
        let mut item = input(NetProto::Tcp, NetState::Closed, 51000, Some(443));
        item.closed = true;
        item.selected = true;
        assert_eq!(classify(&item), Tint::Selected);
    }

    #[test]
    fn the_pill_follows_the_state() {
        assert_eq!(state_tone(NetState::Established, 0), Tone::Ok);
        assert_eq!(state_tone(NetState::CloseWait, 61), Tone::Warn);
        assert_eq!(state_tone(NetState::CloseWait, 10), Tone::Muted);
        assert_eq!(state_tone(NetState::Listen, 0), Tone::Caution);
    }
}
