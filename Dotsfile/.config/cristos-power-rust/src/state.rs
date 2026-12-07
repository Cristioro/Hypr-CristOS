#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Lock,
    Suspend,
    Logout,
    Reboot,
    Shutdown,
    Hibernate,
}

pub struct Card {
    pub argument: &'static str,
    pub title: &'static str,
    pub icon: &'static str,
    pub detail: &'static str,
}

impl Action {
    pub const ALL: [Self; 6] = [
        Self::Lock,
        Self::Suspend,
        Self::Logout,
        Self::Reboot,
        Self::Shutdown,
        Self::Hibernate,
    ];

    pub fn card(self) -> Card {
        let (argument, title, icon, detail) = match self {
            Self::Lock => ("lock", "Bloquear", "󰌾", "Proteger la sesión"),
            Self::Suspend => ("suspend", "Suspender", "󰤄", "Pausar el equipo"),
            Self::Logout => ("logout", "Cerrar sesión", "󰍃", "Salir del escritorio"),
            Self::Reboot => ("reboot", "Reiniciar", "󰜉", "Volver a iniciar"),
            Self::Shutdown => ("shutdown", "Apagar", "󰐥", "Apagar el equipo"),
            Self::Hibernate => ("hibernate", "Hibernar", "󰒲", "Guardar la sesión"),
        };
        Card {
            argument,
            title,
            icon,
            detail,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum View {
    #[default]
    Grid,
    Confirm {
        action: Action,
        approving: bool,
    },
    Closed,
}

pub enum Input {
    Move(i32),
    Choose(Action),
    Activate,
    Cancel,
    Decide(bool),
}

#[derive(Debug, Eq, PartialEq)]
pub enum Effect {
    None,
    Close,
    Execute(Action),
}

#[derive(Default)]
pub struct Menu {
    pub selected: Option<Action>,
    pub can_hibernate: bool,
    pub view: View,
}

impl Menu {
    pub fn available(&self, action: Action) -> bool {
        action != Action::Hibernate || self.can_hibernate
    }

    pub fn handle(&mut self, input: Input) -> Effect {
        match (self.view, input) {
            (View::Grid, Input::Choose(action)) => self.choose(action),
            (View::Grid, Input::Activate) => self
                .selected
                .map_or(Effect::None, |action| self.choose(action)),
            (View::Grid, Input::Move(delta)) => {
                let len = Action::ALL.len() as i32;
                self.selected = Some(match self.selected {
                    None => Action::Lock,
                    Some(current) => (1..=len)
                        .map(|step| {
                            Action::ALL[(current as i32 + step * delta).rem_euclid(len) as usize]
                        })
                        .find(|action| self.available(*action))
                        .unwrap_or(current),
                });
                Effect::None
            }
            (View::Grid, Input::Cancel) => {
                self.view = View::Closed;
                Effect::Close
            }
            (View::Confirm { action, approving }, Input::Move(-1 | 1)) => {
                self.view = View::Confirm {
                    action,
                    approving: !approving,
                };
                Effect::None
            }
            (View::Confirm { action, approving }, Input::Activate) => {
                self.decide(action, approving)
            }
            (View::Confirm { action, .. }, Input::Decide(approve)) => self.decide(action, approve),
            (View::Confirm { action, .. }, Input::Cancel) => self.decide(action, false),
            _ => Effect::None,
        }
    }

    fn choose(&mut self, action: Action) -> Effect {
        if !self.available(action) {
            return Effect::None;
        }
        if matches!(action, Action::Lock | Action::Suspend) {
            self.view = View::Closed;
            Effect::Execute(action)
        } else {
            self.view = View::Confirm {
                action,
                approving: false,
            };
            Effect::None
        }
    }

    fn decide(&mut self, action: Action, approve: bool) -> Effect {
        if approve && self.available(action) {
            self.view = View::Closed;
            Effect::Execute(action)
        } else {
            self.view = View::Grid;
            Effect::None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Effect, Input, Menu, View};

    #[test]
    fn no_action_without_a_selection_or_a_pending_confirmation() {
        let mut menu = Menu::default();
        assert_eq!(menu.handle(Input::Activate), Effect::None);
        assert_eq!(menu.handle(Input::Decide(true)), Effect::None);
        assert_eq!(menu.view, View::Grid);
    }

    #[test]
    fn direct_actions_run_once() {
        for action in [Action::Lock, Action::Suspend] {
            let mut menu = Menu::default();
            assert_eq!(menu.handle(Input::Choose(action)), Effect::Execute(action));
            assert_eq!(menu.handle(Input::Choose(action)), Effect::None);
        }
    }

    #[test]
    fn the_first_enter_on_a_confirmation_cancels() {
        for action in [
            Action::Logout,
            Action::Reboot,
            Action::Shutdown,
            Action::Hibernate,
        ] {
            let mut menu = Menu::default();
            menu.can_hibernate = true;
            assert_eq!(menu.handle(Input::Choose(action)), Effect::None);
            assert_eq!(
                menu.view,
                View::Confirm {
                    action,
                    approving: false
                }
            );
            assert_eq!(menu.handle(Input::Activate), Effect::None);
            assert_eq!(menu.view, View::Grid);
        }
    }

    #[test]
    fn selecting_confirm_then_pressing_enter_executes_only_the_pending_action() {
        let mut menu = Menu::default();
        menu.handle(Input::Choose(Action::Shutdown));
        assert_eq!(menu.handle(Input::Choose(Action::Lock)), Effect::None);
        menu.handle(Input::Move(1));
        assert_eq!(
            menu.handle(Input::Activate),
            Effect::Execute(Action::Shutdown)
        );
        assert_eq!(menu.handle(Input::Decide(true)), Effect::None);
    }

    #[test]
    fn cancel_returns_to_the_grid_then_closes() {
        let mut menu = Menu::default();
        menu.handle(Input::Choose(Action::Reboot));
        assert_eq!(menu.handle(Input::Cancel), Effect::None);
        assert_eq!(menu.view, View::Grid);
        assert_eq!(menu.handle(Input::Cancel), Effect::Close);
    }

    #[test]
    fn unavailable_hibernation_is_skipped_by_arrows_and_cannot_be_chosen() {
        let mut menu = Menu::default();
        menu.handle(Input::Move(1));
        assert_eq!(menu.selected, Some(Action::Lock));
        menu.handle(Input::Move(-1));
        assert_eq!(menu.selected, Some(Action::Shutdown));
        assert_eq!(menu.handle(Input::Choose(Action::Hibernate)), Effect::None);
        assert_eq!(menu.view, View::Grid);
        menu.can_hibernate = true;
        menu.handle(Input::Move(1));
        assert_eq!(menu.selected, Some(Action::Hibernate));
    }
}
