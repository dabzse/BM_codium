//! # Codium Syntax Styling Adapter
//!
//! Connects `codium_core::syntax` tokenization and themes to Floem's `Styling` trait
//! for high-performance, real-time syntax coloring inside `TextEditor`.

use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;
use std::str::FromStr;

use codium_core::syntax::{
    compute_line_end_state, tokenize_line, MultilineState, SyntaxLanguage, SyntaxTheme, TokenType,
};
use codium_core::EolDisplayMode;
use floem::keyboard::Modifiers;
use floem::peniko::Color;
use floem::reactive::{RwSignal, SignalGet};
use floem::text::{Attrs, AttrsList, FamilyOwned, Stretch, Style, Weight};
use floem::views::editor::command::CommandExecuted;
use floem::views::editor::core::buffer::rope_text::{RopeText, RopeTextVal};
use floem::views::editor::core::cursor::CursorAffinity;
use floem::views::editor::core::editor::EditType;
use floem::views::editor::core::selection::Selection;
use floem::views::editor::id::EditorId;
use floem::views::editor::layout::{LineExtraStyle, TextLayoutLine};
use floem::views::editor::phantom_text::{PhantomText, PhantomTextKind, PhantomTextLine};
use floem::views::editor::text::{Document, DocumentPhantom, PreeditData, Styling};
use floem::views::editor::view::{ScreenLines, ScreenLinesBase};
use floem::views::editor::{Editor, EditorStyle};
use lapce_xi_rope::Rope;
use crate::theme::CodiumTheme;

pub struct CodiumStyling {
    pub syntax_theme: RwSignal<SyntaxTheme>,
    pub indent_rainbow: RwSignal<bool>,
    pub language: SyntaxLanguage,
    pub style: Rc<dyn Styling>,
    pub doc: Option<Rc<dyn Document>>,
    pub states: RefCell<Vec<MultilineState>>,
}

impl CodiumStyling {
    pub fn new(
        syntax_theme: RwSignal<SyntaxTheme>,
        indent_rainbow: RwSignal<bool>,
        language: SyntaxLanguage,
        style: Rc<dyn Styling>,
    ) -> Self {
        Self {
            syntax_theme,
            indent_rainbow,
            language,
            style,
            doc: None,
            states: RefCell::new(Vec::new()),
        }
    }

    pub fn set_doc(&mut self, doc: Rc<dyn Document>) {
        self.doc = Some(doc);
    }

    /// Render `oderwat.indent-rainbow` alternating background bands for leading indentation,
    /// highlighting misaligned indentation on non-blank lines in subtle red.
    fn apply_indent_rainbow(
        &self,
        edid: EditorId,
        line: usize,
        line_h: f64,
        layout_line: &mut TextLayoutLine,
    ) {
        if !self.indent_rainbow.get_untracked() {
            return;
        }
        let Some(doc) = &self.doc else {
            return;
        };
        let rope = doc.rope_text();
        if line >= rope.num_lines() {
            return;
        }
        let line_content = rope.line_content(line);
        let tab_w = self.tab_width(edid, line).max(1);

        const RAINBOW: [Color; 4] = [
            Color::from_rgba8(255, 255, 64, 20),  // Yellow
            Color::from_rgba8(127, 255, 127, 20), // Green
            Color::from_rgba8(255, 127, 255, 20), // Magenta
            Color::from_rgba8(79, 236, 236, 20),  // Cyan
        ];
        const ERROR_COLOR: Color = Color::from_rgba8(180, 32, 32, 64);

        let mut step_start = 0usize;
        let mut visual_col = 0usize;
        let mut level = 0usize;
        let mut end_byte = line_content.len();
        let mut has_content = false;
        let mut segments: Vec<(usize, usize, usize)> = Vec::new();

        for (idx, ch) in line_content.char_indices() {
            match ch {
                ' ' => {
                    visual_col += 1;
                    if visual_col % tab_w == 0 {
                        segments.push((step_start, idx + 1, level));
                        level += 1;
                        step_start = idx + 1;
                    }
                }
                '\t' => {
                    let next_tab = ((visual_col / tab_w) + 1) * tab_w;
                    visual_col = next_tab;
                    segments.push((step_start, idx + 1, level));
                    level += 1;
                    step_start = idx + 1;
                }
                '\r' | '\n' => {
                    end_byte = idx;
                    break;
                }
                _ => {
                    has_content = true;
                    end_byte = idx;
                    break;
                }
            }
        }

        if end_byte == 0 {
            return;
        }

        if has_content && (visual_col % tab_w != 0) {
            let p0 = layout_line.text.hit_position(0);
            let p1 = layout_line.text.hit_position(end_byte);
            if p0.line == p1.line && p1.point.x > p0.point.x {
                layout_line.extra_style.push(LineExtraStyle {
                    x: p0.point.x,
                    y: p0.line as f64 * line_h,
                    width: Some(p1.point.x - p0.point.x),
                    height: line_h,
                    bg_color: Some(ERROR_COLOR),
                    under_line: None,
                    wave_line: None,
                });
            }
            return;
        }

        for (s, e, lvl) in segments {
            let p0 = layout_line.text.hit_position(s);
            let p1 = layout_line.text.hit_position(e);
            if p0.line == p1.line && p1.point.x > p0.point.x {
                layout_line.extra_style.push(LineExtraStyle {
                    x: p0.point.x,
                    y: p0.line as f64 * line_h,
                    width: Some(p1.point.x - p0.point.x),
                    height: line_h,
                    bg_color: Some(RAINBOW[lvl % RAINBOW.len()]),
                    under_line: None,
                    wave_line: None,
                });
            }
        }
    }

    fn get_line_start_state(&self, line: usize) -> MultilineState {
        if line == 0 {
            return MultilineState::Normal;
        }
        let mut cache = self.states.borrow_mut();
        if line < cache.len() {
            return cache[line];
        }

        let mut cur_state = if cache.is_empty() {
            MultilineState::Normal
        } else {
            *cache.last().unwrap()
        };

        if let Some(doc) = &self.doc {
            let rope = doc.rope_text();
            let total = rope.num_lines();
            let mut idx = cache.len();
            while idx < line && idx < total {
                let content = rope.line_content(idx);
                cur_state = compute_line_end_state(self.language, &content, cur_state);
                cache.push(cur_state);
                idx += 1;
            }
        }
        cur_state
    }
}

impl Styling for CodiumStyling {
    fn id(&self) -> u64 {
        self.style.id()
    }

    fn font_size(&self, edid: EditorId, line: usize) -> usize {
        self.style.font_size(edid, line)
    }

    fn line_height(&self, edid: EditorId, line: usize) -> f32 {
        self.style.line_height(edid, line)
    }

    fn font_family(&self, edid: EditorId, line: usize) -> Cow<'_, [FamilyOwned]> {
        self.style.font_family(edid, line)
    }

    fn weight(&self, edid: EditorId, line: usize) -> Weight {
        self.style.weight(edid, line)
    }

    fn italic_style(&self, edid: EditorId, line: usize) -> Style {
        self.style.italic_style(edid, line)
    }

    fn stretch(&self, edid: EditorId, line: usize) -> Stretch {
        self.style.stretch(edid, line)
    }

    fn indent_line(&self, edid: EditorId, line: usize, line_content: &str) -> usize {
        self.style.indent_line(edid, line, line_content)
    }

    fn tab_width(&self, edid: EditorId, line: usize) -> usize {
        self.style.tab_width(edid, line)
    }

    fn atomic_soft_tabs(&self, edid: EditorId, line: usize) -> bool {
        self.style.atomic_soft_tabs(edid, line)
    }

    fn apply_attr_styles(
        &self,
        _edid: EditorId,
        _style: &EditorStyle,
        line: usize,
        default: Attrs,
        attrs: &mut AttrsList,
    ) {
        attrs.clear_spans();
        if let Some(doc) = &self.doc {
            let rope = doc.rope_text();
            if line >= rope.num_lines() {
                return;
            }
            let line_content = rope.line_content(line);
            let start_state = self.get_line_start_state(line);
            let tokens = tokenize_line(self.language, &line_content, start_state);
            let theme = self.syntax_theme.get_untracked();

            for span in tokens.tokens {
                if let Some(color_hex) = theme.color_for_token(span.token_type) {
                    if let Ok(color) = Color::from_str(color_hex) {
                        let mut attr = default.clone().color(color);
                        if span.token_type == TokenType::Comment || span.token_type == TokenType::DocComment {
                            attr = attr.style(Style::Italic);
                        } else if span.token_type == TokenType::Keyword || span.token_type == TokenType::Macro {
                            attr = attr.weight(Weight::BOLD);
                        }
                        let len = line_content.len();
                        let start = span.range.start.min(len);
                        let end = span.range.end.min(len);
                        if start < end {
                            attrs.add_span(start..end, attr);
                        }
                    }
                }
            }
        }
    }

    fn apply_layout_styles(
        &self,
        edid: EditorId,
        style: &EditorStyle,
        line: usize,
        layout_line: &mut TextLayoutLine,
    ) {
        self.style.apply_layout_styles(edid, style, line, layout_line);

        let line_h = f64::from(self.line_height(edid, line));
        self.apply_indent_rainbow(edid, line, line_h, layout_line);

        for (offset, size, col, phantom) in layout_line.phantom_text.offset_size_iter() {
            if let Some(bg) = phantom.bg {
                let start_col = col + offset;
                let end_col = start_col + size;
                let p0 = layout_line.text.hit_position(start_col);
                let p1 = layout_line.text.hit_position(end_col);
                if p0.line == p1.line && p1.point.x > p0.point.x {
                    let top_y = p0.line as f64 * line_h;
                    layout_line.extra_style.push(LineExtraStyle {
                        x: p0.point.x - 1.5,
                        y: top_y + 2.0,
                        width: Some((p1.point.x - p0.point.x) + 3.0),
                        height: (line_h - 4.0).max(10.0),
                        bg_color: Some(bg),
                        under_line: None,
                        wave_line: None,
                    });
                }
            }
        }
    }

    fn paint_caret(&self, edid: EditorId, line: usize) -> bool {
        self.style.paint_caret(edid, line)
    }
}

/// Document wrapper that injects end-of-line (EOL) phantom indicators
/// (`scintilla` badges or `medo64.render-crlf` symbols) while delegating
/// all editing and buffer operations to the underlying `TextDocument`.
pub struct CodiumDocument {
    pub inner: Rc<dyn Document>,
    pub eol_mode: RwSignal<EolDisplayMode>,
    pub theme: RwSignal<CodiumTheme>,
}

impl CodiumDocument {
    pub fn new(
        inner: Rc<dyn Document>,
        eol_mode: RwSignal<EolDisplayMode>,
        theme: RwSignal<CodiumTheme>,
    ) -> Self {
        Self {
            inner,
            eol_mode,
            theme,
        }
    }
}

impl DocumentPhantom for CodiumDocument {
    fn phantom_text(&self, edid: EditorId, styling: &EditorStyle, line: usize) -> PhantomTextLine {
        let mut phantom = self.inner.phantom_text(edid, styling, line);
        let mode = self.eol_mode.get_untracked();
        if mode == EolDisplayMode::None {
            return phantom;
        }

        let rope = self.inner.rope_text();
        if line >= rope.num_lines() {
            return phantom;
        }

        let line_content = rope.line_content(line);
        let (stripped_len, eol_kind) = if line_content.ends_with("\r\n") {
            (line_content.len() - 2, "CRLF")
        } else if line_content.ends_with('\n') {
            (line_content.len() - 1, "LF")
        } else if line_content.ends_with('\r') {
            (line_content.len() - 1, "CR")
        } else {
            return phantom;
        };

        let t = self.theme.get_untracked();

        match mode {
            EolDisplayMode::None => {}
            EolDisplayMode::Medo64RenderCrlf => {
                let symbol = match eol_kind {
                    "CRLF" => "↵",
                    "LF" => "↓",
                    "CR" => "←",
                    _ => "",
                };
                if !symbol.is_empty() {
                    phantom.text.push(PhantomText {
                        kind: PhantomTextKind::InlayHint,
                        col: stripped_len,
                        affinity: Some(CursorAffinity::Backward),
                        text: symbol.to_string(),
                        font_size: None,
                        fg: Some(t.fg_muted.with_alpha(0.65)),
                        bg: None,
                        under_line: None,
                    });
                }
            }
            EolDisplayMode::Scintilla => {
                let badge_bg = t.fg_muted.with_alpha(0.85);
                let badge_fg = t.bg_editor;
                match eol_kind {
                    "CRLF" => {
                        phantom.text.push(PhantomText {
                            kind: PhantomTextKind::InlayHint,
                            col: stripped_len,
                            affinity: Some(CursorAffinity::Backward),
                            text: "CR".to_string(),
                            font_size: Some(9),
                            fg: Some(badge_fg),
                            bg: Some(badge_bg),
                            under_line: None,
                        });
                        phantom.text.push(PhantomText {
                            kind: PhantomTextKind::InlayHint,
                            col: stripped_len,
                            affinity: Some(CursorAffinity::Backward),
                            text: " ".to_string(),
                            font_size: Some(6),
                            fg: None,
                            bg: None,
                            under_line: None,
                        });
                        phantom.text.push(PhantomText {
                            kind: PhantomTextKind::InlayHint,
                            col: stripped_len,
                            affinity: Some(CursorAffinity::Backward),
                            text: "LF".to_string(),
                            font_size: Some(9),
                            fg: Some(badge_fg),
                            bg: Some(badge_bg),
                            under_line: None,
                        });
                    }
                    "LF" | "CR" => {
                        phantom.text.push(PhantomText {
                            kind: PhantomTextKind::InlayHint,
                            col: stripped_len,
                            affinity: Some(CursorAffinity::Backward),
                            text: eol_kind.to_string(),
                            font_size: Some(9),
                            fg: Some(badge_fg),
                            bg: Some(badge_bg),
                            under_line: None,
                        });
                    }
                    _ => {}
                }
            }
        }

        phantom
    }

    fn has_multiline_phantom(&self, edid: EditorId, styling: &EditorStyle) -> bool {
        self.inner.has_multiline_phantom(edid, styling)
    }
}

impl Document for CodiumDocument {
    fn text(&self) -> Rope {
        self.inner.text()
    }

    fn rope_text(&self) -> RopeTextVal {
        self.inner.rope_text()
    }

    fn cache_rev(&self) -> RwSignal<u64> {
        self.inner.cache_rev()
    }

    fn find_unmatched(&self, offset: usize, previous: bool, ch: char) -> usize {
        self.inner.find_unmatched(offset, previous, ch)
    }

    fn find_matching_pair(&self, offset: usize) -> usize {
        self.inner.find_matching_pair(offset)
    }

    fn preedit(&self) -> PreeditData {
        self.inner.preedit()
    }

    fn compute_screen_lines(
        &self,
        editor: &Editor,
        base: RwSignal<ScreenLinesBase>,
    ) -> ScreenLines {
        self.inner.compute_screen_lines(editor, base)
    }

    fn run_command(
        &self,
        ed: &Editor,
        cmd: &floem::views::editor::command::Command,
        count: Option<usize>,
        modifiers: Modifiers,
    ) -> CommandExecuted {
        self.inner.run_command(ed, cmd, count, modifiers)
    }

    fn receive_char(&self, ed: &Editor, c: &str) {
        self.inner.receive_char(ed, c);
    }

    fn edit(&self, iter: &mut dyn Iterator<Item = (Selection, &str)>, edit_type: EditType) {
        self.inner.edit(iter, edit_type);
    }
}
