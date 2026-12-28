//! Whether variants are looked up, and where. Until somebody says yes, no file gets to know the
//! service.

use super::app::{Cursor, Move};
use hgvs_sh::{Client, LookingUp, VcfError, VcfView};
use ratatui::crossterm::event::KeyCode;

/// The genome builds that a service can have.
pub(super) const BUILDS: [&str; 2] = ["GRCh38", "GRCh37"];

/// A question about look-ups that stands over everything else.
#[derive(Clone, Copy, Debug)]
pub(super) enum Asks {
    /// Whether variants may be sent.
    Yes,
    /// The build of the file, because its header doesn't name it.
    Build(Cursor),
}

/// The service, and what somebody said about it.
#[derive(Debug)]
pub(super) struct Service {
    /// Or why there is none.
    pub(super) client: Result<Client, String>,
    /// What a command needs to ask the same service.
    pub(super) flags: String,
    /// Somebody said yes. It holds until the program ends.
    is_agreed: bool,
    /// The same from the command line, so for every kind of file.
    pub(super) always: bool,
    /// Nothing is looked up for now.
    is_off: bool,
    pub(super) asks: Option<Asks>,
}

impl Service {
    pub(super) fn new(client: Result<Client, String>, flags: String, is_agreed: bool) -> Self {
        Self {
            client,
            flags,
            is_agreed,
            always: is_agreed,
            is_off: false,
            asks: None,
        }
    }

    /// The service for the next file.
    pub(super) fn for_file(&self) -> Option<Client> {
        let is_on = self.is_agreed && !self.is_off;
        self.client.as_ref().ok().filter(|_| is_on).cloned()
    }

    /// Somebody wants look-ups, or to have those again that failed, or none for now.
    pub(super) fn turn(
        &mut self,
        view: &mut VcfView,
        lacks_answers: bool,
        notice: &mut Option<String>,
    ) {
        let looks = view.look_ups();
        let lacks_answers = lacks_answers || looks.failed + view.progress().failed > 0;
        match looks.now {
            LookingUp::Off => match &self.client {
                Err(fault) => *notice = Some(fault.clone()),
                Ok(_) if !self.is_agreed => self.asks = Some(Asks::Yes),
                Ok(_) => self.turn_on(view, notice),
            },
            LookingUp::Waits | LookingUp::Stopped => view.look_all_up(),
            LookingUp::Silent => self.try_again(view, notice),
            LookingUp::On if lacks_answers => self.try_again(view, notice),
            LookingUp::Starting | LookingUp::On | LookingUp::Runs => {
                view.stop_looking_up();
                self.is_off = true;
                *notice = Some("Nothing more is looked up. l goes on.".to_owned());
            }
        }
    }

    fn try_again(&self, view: &mut VcfView, notice: &mut Option<String>) {
        if let Err(error) = view.try_again() {
            *notice = Some(error.to_string());
        }
    }

    fn turn_on(&mut self, view: &mut VcfView, notice: &mut Option<String>) {
        self.is_off = false;
        let Ok(client) = &self.client else { return };
        match view.look_up(client) {
            Ok(()) => self.asks = None,
            Err(error) if needs_build(&error) => self.asks = Some(Asks::Build(Cursor::default())),
            Err(error) => {
                self.asks = None;
                *notice = Some(error.to_string());
            }
        }
    }

    /// A key while a question stands there. True once variants are looked up.
    pub(super) fn answer(
        &mut self,
        code: KeyCode,
        view: &mut VcfView,
        notice: &mut Option<String>,
    ) -> bool {
        match (&mut self.asks, code) {
            (Some(_), KeyCode::Esc | KeyCode::Char('n')) => {
                self.asks = None;
                return false;
            }
            (Some(Asks::Yes), KeyCode::Char('y')) => {
                self.is_agreed = true;
                self.turn_on(view, notice);
            }
            (Some(Asks::Build(cursor)), KeyCode::Enter) => {
                let build = BUILDS.get(cursor.mark).copied().unwrap_or_default();
                match view.name_build(build) {
                    Ok(()) => self.turn_on(view, notice),
                    Err(error) => {
                        self.asks = None;
                        *notice = Some(error.to_string());
                    }
                }
            }
            (Some(Asks::Build(cursor)), code) => {
                if let Some(way) = Move::of(code, false) {
                    cursor.go(way, BUILDS.len());
                    cursor.fit(BUILDS.len(), BUILDS.len());
                }
            }
            _ => {}
        }
        self.asks.is_none() && view.look_ups().address.is_some()
    }
}

/// Whether the header leaves the build open, so that a person can say it.
pub(super) fn needs_build(error: &VcfError) -> bool {
    error.code() == "assembly_needed"
}
