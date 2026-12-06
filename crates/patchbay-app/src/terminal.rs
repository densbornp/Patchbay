//! Selectable terminal output: a read-only `text_editor` content that only grows at
//! the end (keeping the user's selection) and colours stderr lines.

use std::ops::Range;
use std::sync::Arc;

use iced::advanced::text::Highlighter;
use iced::widget::text_editor::{Action, Content, Edit, Motion};
use patchbay_core::ssh::OutputLine;

/// One server's output as editor text.
#[derive(Default)]
pub struct TerminalText {
    pub content: Content,
    /// Indexes of the lines that came from stderr.
    pub stderr: StderrLines,
    lines: usize,
}

impl TerminalText {
    pub fn from_lines<'a>(lines: impl IntoIterator<Item = &'a OutputLine>) -> Self {
        let mut text = String::new();
        let mut stderr = vec![];
        let mut count = 0;
        for (i, line) in lines.into_iter().enumerate() {
            if i > 0 {
                text.push('\n');
            }
            let (s, is_err) = split(line);
            text.push_str(s);
            if is_err {
                stderr.push(i);
            }
            count = i + 1;
        }
        Self {
            content: Content::with_text(&text),
            stderr: StderrLines(Arc::new(stderr)),
            lines: count,
        }
    }

    /// Appends a line at the end without moving the user's cursor or selection.
    pub fn push(&mut self, line: &OutputLine) {
        let (s, is_err) = split(line);
        let saved = self.content.cursor();
        self.content.perform(Action::Move(Motion::DocumentEnd));
        let text = if self.lines == 0 {
            s.to_string()
        } else {
            format!("\n{s}")
        };
        self.content
            .perform(Action::Edit(Edit::Paste(Arc::new(text))));
        if is_err {
            Arc::make_mut(&mut self.stderr.0).push(self.lines);
        }
        self.lines += 1;
        self.content.move_to(saved);
    }

    /// Clicks, drags, selections and cursor moves; edits are ignored (read-only).
    pub fn perform(&mut self, action: Action) {
        if !action.is_edit() {
            self.content.perform(action);
        }
    }

    pub fn has_selection(&self) -> bool {
        self.content.cursor().selection.is_some()
    }
}

fn split(line: &OutputLine) -> (&str, bool) {
    match line {
        OutputLine::Stdout(s) => (s, false),
        OutputLine::Stderr(s) => (s, true),
    }
}

/// Settings of [`StderrHighlighter`]. Compared by pointer first: the list is only
/// replaced (and the text re-highlighted) when a new stderr line arrives.
#[derive(Debug, Clone, Default)]
pub struct StderrLines(pub Arc<Vec<usize>>);

impl PartialEq for StderrLines {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

/// Marks whole stderr lines; the view turns the mark into the stderr colour.
pub struct StderrHighlighter {
    lines: Arc<Vec<usize>>,
    current: usize,
}

impl Highlighter for StderrHighlighter {
    type Settings = StderrLines;
    type Highlight = ();
    type Iterator<'a> = std::option::IntoIter<(Range<usize>, ())>;

    fn new(settings: &Self::Settings) -> Self {
        Self {
            lines: settings.0.clone(),
            current: 0,
        }
    }

    fn update(&mut self, settings: &Self::Settings) {
        self.lines = settings.0.clone();
        self.current = 0;
    }

    fn change_line(&mut self, line: usize) {
        self.current = self.current.min(line);
    }

    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        let index = self.current;
        self.current += 1;
        self.lines
            .binary_search(&index)
            .is_ok()
            .then_some((0..line.len(), ()))
            .into_iter()
    }

    fn current_line(&self) -> usize {
        self.current
    }
}

/// Wraps the terminal and reports right clicks with the pointer position and the
/// terminal's bounds (both in window coordinates), for the context menu.
pub struct RightClick<'a, Message> {
    content: iced::Element<'a, Message>,
    on_press: Box<dyn Fn(iced::Point, iced::Rectangle) -> Message + 'a>,
}

impl<'a, Message> RightClick<'a, Message> {
    pub fn new(
        content: impl Into<iced::Element<'a, Message>>,
        on_press: impl Fn(iced::Point, iced::Rectangle) -> Message + 'a,
    ) -> Self {
        Self {
            content: content.into(),
            on_press: Box::new(on_press),
        }
    }
}

mod right_click {
    use iced::advanced::widget::{Operation, Tree};
    use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
    use iced::{Event, Length, Rectangle, Size, Theme, Vector};

    use super::RightClick;

    impl<Message> Widget<Message, Theme, iced::Renderer> for RightClick<'_, Message> {
        fn children(&self) -> Vec<Tree> {
            vec![Tree::new(&self.content)]
        }

        fn diff(&self, tree: &mut Tree) {
            tree.diff_children(std::slice::from_ref(&self.content));
        }

        fn size(&self) -> Size<Length> {
            self.content.as_widget().size()
        }

        fn layout(
            &mut self,
            tree: &mut Tree,
            renderer: &iced::Renderer,
            limits: &layout::Limits,
        ) -> layout::Node {
            self.content
                .as_widget_mut()
                .layout(&mut tree.children[0], renderer, limits)
        }

        fn operate(
            &mut self,
            tree: &mut Tree,
            layout: Layout<'_>,
            renderer: &iced::Renderer,
            operation: &mut dyn Operation,
        ) {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                operation,
            );
        }

        fn update(
            &mut self,
            tree: &mut Tree,
            event: &Event,
            layout: Layout<'_>,
            cursor: mouse::Cursor,
            renderer: &iced::Renderer,
            clipboard: &mut dyn Clipboard,
            shell: &mut Shell<'_, Message>,
            viewport: &Rectangle,
        ) {
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
            if shell.is_event_captured() {
                return;
            }
            if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) = event
                && let Some(at) = cursor.position_over(layout.bounds())
            {
                shell.publish((self.on_press)(at, layout.bounds()));
                shell.capture_event();
            }
        }

        fn mouse_interaction(
            &self,
            tree: &Tree,
            layout: Layout<'_>,
            cursor: mouse::Cursor,
            viewport: &Rectangle,
            renderer: &iced::Renderer,
        ) -> mouse::Interaction {
            self.content.as_widget().mouse_interaction(
                &tree.children[0],
                layout,
                cursor,
                viewport,
                renderer,
            )
        }

        fn draw(
            &self,
            tree: &Tree,
            renderer: &mut iced::Renderer,
            theme: &Theme,
            style: &renderer::Style,
            layout: Layout<'_>,
            cursor: mouse::Cursor,
            viewport: &Rectangle,
        ) {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout,
                cursor,
                viewport,
            );
        }

        fn overlay<'b>(
            &'b mut self,
            tree: &'b mut Tree,
            layout: Layout<'b>,
            renderer: &iced::Renderer,
            viewport: &Rectangle,
            translation: Vector,
        ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
            self.content.as_widget_mut().overlay(
                &mut tree.children[0],
                layout,
                renderer,
                viewport,
                translation,
            )
        }
    }

    impl<'a, Message: 'a> From<RightClick<'a, Message>> for iced::Element<'a, Message> {
        fn from(w: RightClick<'a, Message>) -> Self {
            iced::Element::new(w)
        }
    }
}

/// Size of the terminal context menu, to keep it inside the terminal.
pub const MENU_SIZE: iced::Size = iced::Size::new(190.0, 84.0);

/// Top-left corner for the context menu: at the pointer, moved left/up when it would
/// stick out of the terminal.
pub fn menu_position(at: iced::Point, bounds: iced::Rectangle) -> iced::Point {
    let x = at.x.min(bounds.x + bounds.width - MENU_SIZE.width - 6.0);
    let y = at.y.min(bounds.y + bounds.height - MENU_SIZE.height - 6.0);
    iced::Point::new(x.max(bounds.x), y.max(bounds.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(s: &str) -> OutputLine {
        OutputLine::Stdout(s.into())
    }
    fn err(s: &str) -> OutputLine {
        OutputLine::Stderr(s.into())
    }

    #[test]
    fn appending_matches_building_at_once() {
        let lines = [out("one"), err("two"), out(""), out("four"), err("five")];
        let mut t = TerminalText::default();
        for l in &lines {
            t.push(l);
        }
        let built = TerminalText::from_lines(&lines);
        assert_eq!(t.content.text(), built.content.text());
        assert_eq!(t.content.text().trim_end(), "one\ntwo\n\nfour\nfive");
        assert_eq!(*t.stderr.0, [1, 4]);
        assert_eq!(t.stderr, built.stderr);
    }

    #[test]
    fn appending_keeps_the_selection() {
        let mut t = TerminalText::from_lines(&[out("hello world"), out("second")]);
        t.perform(Action::SelectAll);
        let before = t.content.selection();
        t.push(&out("third"));
        assert_eq!(t.content.selection(), before);
        assert_eq!(t.content.text().trim_end(), "hello world\nsecond\nthird");
        assert!(t.has_selection());
    }

    #[test]
    fn edits_are_ignored() {
        let mut t = TerminalText::from_lines(&[out("keep me")]);
        t.perform(Action::SelectAll);
        t.perform(Action::Edit(Edit::Delete));
        t.perform(Action::Edit(Edit::Insert('x')));
        assert_eq!(t.content.text().trim_end(), "keep me");
    }

    #[test]
    fn menu_stays_inside_the_terminal() {
        let bounds =
            iced::Rectangle::new(iced::Point::new(100.0, 50.0), iced::Size::new(400.0, 300.0));
        let p = |x, y| menu_position(iced::Point::new(x, y), bounds);
        assert_eq!(p(150.0, 80.0), iced::Point::new(150.0, 80.0));
        let corner = p(495.0, 345.0);
        assert!(corner.x + MENU_SIZE.width <= 500.0 && corner.y + MENU_SIZE.height <= 350.0);
    }

    #[test]
    fn highlighter_marks_stderr_lines() {
        let mut h = StderrHighlighter::new(&StderrLines(Arc::new(vec![1])));
        assert_eq!(h.highlight_line("a").count(), 0);
        assert_eq!(h.highlight_line("err").collect::<Vec<_>>(), [(0..3, ())]);
        h.change_line(1);
        assert_eq!(h.current_line(), 1);
    }
}
