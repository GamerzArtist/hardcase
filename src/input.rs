fn click_event(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: e::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::default(),
    }
}
fn key_event(key: e::Key, pressed: bool, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        pressed,
        physical_key: Some(key),
        repeat: false,
        modifiers,
    }
}
fn keycode(key: Key) -> Option<e::Key> {
    use e::Key as E;
    Some(match key {
        Key::Enter | Key::NumPadEnter => E::Enter,
        Key::Space => E::Space,
        Key::Tab => E::Tab,
        Key::Escape => E::Escape,
        Key::Left => E::ArrowLeft,
        Key::Right => E::ArrowRight,
        Key::Up => E::ArrowUp,
        Key::Down => E::ArrowDown,
        Key::Backspace => E::Backspace,
        Key::Delete => E::Delete,
        Key::Home => E::Home,
        Key::End => E::End,
        Key::PageUp => E::PageUp,
        Key::PageDown => E::PageDown,
        Key::F5 => E::F5,
        Key::A => E::A,
        Key::V => E::V,
        Key::X => E::X,
        Key::D => E::D,
        Key::L => E::L,
        Key::P => E::P,
        Key::C => E::C,
        Key::R => E::R,
        Key::N => E::N,
        Key::F => E::F,
        Key::Z => E::Z,
        _ => return None,
    })
}
#[derive(Clone, Default)]
struct TextEvents(std::rc::Rc<std::cell::RefCell<String>>);
impl minifb::InputCallback for TextEvents {
    fn add_char(&mut self, c: u32) {
        if let Some(ch) = char::from_u32(c).filter(|ch| !ch.is_control()) {
            self.0.borrow_mut().push(ch)
        }
    }
}
