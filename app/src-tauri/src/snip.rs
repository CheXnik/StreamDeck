// ================================================ // ОБЛАСТЬ ЭКРАНА С ПОМЕТКАМИ
// Действие «Скриншот» → «Область»: экран замирает и темнеет, человек выделяет кусок мышью, рисует поверх (перо, маркер,
// стрелка, рамка, овал, текст, мозаика) и забирает картинку. Как «Ножницы» Windows, но открывается сразу: программа
// и так работает в трее, запускать нечего.
//
// Здесь - чистая логика одного монитора (Editor): что выделено, что нарисовано, где кнопки панели и что значит каждый
// щелчок. Без окон и рисования, поэтому проверяется тестами. Окна и Direct2D - snip/win.rs.
//
// Координаты - пиксели снимка этого монитора (окно закрывает его целиком, пиксель в пиксель). Пометки привязаны
// к картинке, а не к выделению: сдвинул край - нарисованное осталось на месте.
#![cfg_attr(not(windows), allow(dead_code))] // окна есть пока только у Windows, а логика и тесты - общие
use crate::config::ShotTo;
use crate::shot::{Frame, Monitor};

#[cfg(windows)]
mod win;

/// Что программе делать со снимком. Зовутся из потока окна выделения
pub struct Ask {
    pub to: ShotTo,                                               // куда отдать по «Готово»
    pub copy: Box<dyn Fn(Frame) -> bool + Send + Sync>,           // выделили - сразу в буфер обмена, как «Ножницы»; true - она там
    // «Готово»: готовая картинка с пометками и куда её; None - она уже в буфере обмена, и больше никуда не надо
    pub done: Box<dyn Fn(Monitor, Frame, Option<ShotTo>) + Send>,
    pub fail: Box<dyn Fn(String) + Send>,                         // не открылось или сломалось по дороге
}

/// Что осталось отдать, если эта самая картинка уже в буфере обмена (there): второй раз не класть - в истории буфера (Win+V)
/// была бы пара
fn left(to: ShotTo, there: bool) -> Option<ShotTo> {
    match to {
        ShotTo::Both if there => Some(ShotTo::File),
        ShotTo::Clipboard if there => None,
        to => Some(to),
    }
}

/// Открыть выделение на всех мониторах. Не ждёт человека: окна живут в своём потоке
#[cfg(windows)]
pub use win::open;

#[cfg(not(windows))]
pub fn open(_: Ask) -> Result<(), String> {
    Err("выделить область пока можно только на Windows".into())
}


// ================================================ // ГЕОМЕТРИЯ
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Pt {
    pub x: f32,
    pub y: f32,
}

pub fn pt(x: f32, y: f32) -> Pt {
    Pt { x, y }
}

impl Pt {
    fn far(self, o: Pt) -> f32 {
        (self.x - o.x).hypot(self.y - o.y)
    }
}

/// Прямоугольник: левый и верхний края входят, правый и нижний - нет
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Area {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}

impl Area {
    pub fn new(l: f32, t: f32, r: f32, b: f32) -> Area {
        Area { l, t, r, b }
    }
    /// Между двумя точками, в любом порядке
    fn span(a: Pt, b: Pt) -> Area {
        Area { l: a.x.min(b.x), t: a.y.min(b.y), r: a.x.max(b.x), b: a.y.max(b.y) }
    }
    pub fn w(&self) -> f32 {
        self.r - self.l
    }
    pub fn h(&self) -> f32 {
        self.b - self.t
    }
    pub fn has(&self, p: Pt) -> bool {
        p.x >= self.l && p.x < self.r && p.y >= self.t && p.y < self.b
    }
    pub fn grow(&self, d: f32) -> Area {
        Area { l: self.l - d, t: self.t - d, r: self.r + d, b: self.b + d }
    }
    pub fn mid(&self) -> Pt {
        pt((self.l + self.r) / 2.0, (self.t + self.b) / 2.0)
    }
}


// ================================================ // ПОМЕТКИ И ПАНЕЛЬ
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Pen,
    Marker,
    Arrow,
    Box,
    Oval,
    Text,
    Blur,
}

pub const TOOLS: [Tool; 7] = [Tool::Pen, Tool::Marker, Tool::Arrow, Tool::Box, Tool::Oval, Tool::Text, Tool::Blur];
pub const COLORS: [u32; 7] = [0xff3b30, 0xff9500, 0xffd60a, 0x30d158, 0x0a84ff, 0xffffff, 0x111113];
pub const SIZES: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Btn {
    Tool(Tool),
    Color(usize),
    Size(usize),
    Undo,
    Redo,
    Done,
    Close,
}

impl Btn {
    /// Подсказка при наведении; в скобках - клавиша
    pub fn tip(self) -> &'static str {
        match self {
            Btn::Tool(Tool::Pen) => "Перо (P)",
            Btn::Tool(Tool::Marker) => "Маркер (M)",
            Btn::Tool(Tool::Arrow) => "Стрелка (A)",
            Btn::Tool(Tool::Box) => "Рамка (R)",
            Btn::Tool(Tool::Oval) => "Овал (O)",
            Btn::Tool(Tool::Text) => "Текст (T)",
            Btn::Tool(Tool::Blur) => "Мозаика (B)",
            Btn::Color(_) => "Цвет",
            Btn::Size(_) => "Толщина (колесо мыши)",
            Btn::Undo => "Отменить (Ctrl+Z)",
            Btn::Redo => "Вернуть (Ctrl+Y)",
            Btn::Done => "Готово (Enter)",
            Btn::Close => "Закрыть (Esc)",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Pen(Vec<Pt>),
    Marker(Vec<Pt>),
    Arrow(Pt, Pt), // от - куда (там наконечник)
    Box(Area),
    Oval(Area),
    Text(Pt, String), // левый верхний угол
    Blur(Area),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub shape: Shape,
    pub color: u32,
    pub size: usize, // 0..SIZES
}

impl Mark {
    /// Толщина линии (у текста - высота букв) при масштабе экрана 100 %
    pub fn width(&self) -> f32 {
        let of: [f32; SIZES] = match self.shape {
            Shape::Marker(_) => [12.0, 20.0, 32.0],
            Shape::Text(..) => [18.0, 26.0, 40.0],
            _ => [2.5, 4.5, 8.0],
        };
        of[self.size.min(SIZES - 1)]
    }
}

/// Панель инструментов: место и кнопки
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub area: Area,
    pub items: Vec<(Btn, Area)>,
    pub seps: Vec<f32>, // x разделителей групп
    pub k: f32,         // её масштаб: как у монитора, а на узком - мельче, чтобы влезла
}

impl Bar {
    /// Кнопка под точкой
    fn at(&self, p: Pt) -> Option<Btn> {
        self.items.iter().find(|(_, a)| a.has(p)).map(|(b, _)| *b)
    }
}


// ================================================ // РЕДАКТОР
/// Что нажали на клавиатуре (буквы - по клавише, раскладка не важна)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Enter { shift: bool },
    Esc,
    Back,
    Undo,
    Redo,
    Copy,
    Save,
    All,
    Pick(Tool),
}

/// Что делать окну после события
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Nothing,
    Redraw,
    Selected,             // выделили или подвинули без пометок: картинку - в буфер обмена
    Done(Option<ShotTo>), // забрать картинку; куда - если отличается от заданного в действии
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointer {
    Cross,
    Arrow,
    Hand,
    Text,
    Move,
    Horizontal,
    Vertical,
    Down, // ↘↖
    Up,   // ↗↙
}

/// Какие края тянут
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
struct Edges {
    l: bool,
    t: bool,
    r: bool,
    b: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    No,
    Select(Pt),
    Move(Pt, Area),
    Edge(Edges, Area), // от какого выделения тянут: край можно перетащить и через противоположный
    Draw(Pt),
}

const MIN_SIDE: f32 = 4.0; // меньше - это щелчок, а не выделение

pub struct Editor {
    pub w: f32,
    pub h: f32,
    pub scale: f32, // масштаб монитора: 1.5 = 150 %
    pub sel: Option<Area>,
    pub marks: Vec<Mark>,
    redo: Vec<Mark>,
    pub draft: Option<Mark>,           // то, что рисуют прямо сейчас
    pub edit: Option<(Pt, String)>,    // текст, который печатают
    pub tool: Option<Tool>,            // None - выделение можно двигать
    pub color: usize,
    pub size: usize,
    pub hover: Option<Btn>,
    drag: Drag,
}

impl Editor {
    pub fn new(w: u32, h: u32, scale: f32) -> Editor {
        Editor {
            w: w as f32,
            h: h as f32,
            scale,
            sel: None,
            marks: vec![],
            redo: vec![],
            draft: None,
            edit: None,
            tool: None,
            color: 0,
            size: 1,
            hover: None,
            drag: Drag::No,
        }
    }

    /// Начать заново: выделение и пометки убрать, выбранные инструмент, цвет и толщина остаются
    pub fn clear(&mut self) {
        self.sel = None;
        self.marks.clear();
        self.redo.clear();
        self.draft = None;
        self.edit = None;
        self.hover = None;
        self.drag = Drag::No;
    }

    /// Есть что терять: пометки или недописанный текст
    pub fn drawn(&self) -> bool {
        !self.marks.is_empty() || self.draft.is_some() || self.edit.as_ref().is_some_and(|(_, s)| !s.is_empty())
    }

    /// Выделение двигают или растягивают: панель прячется, виден размер
    pub fn sizing(&self) -> bool {
        matches!(self.drag, Drag::Select(_) | Drag::Move(..) | Drag::Edge(..))
    }

    pub fn can_undo(&self) -> bool {
        !self.marks.is_empty() || self.edit.as_ref().is_some_and(|(_, s)| !s.is_empty())
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Пометка, в которую превратится печатаемый текст
    pub fn typing(&self) -> Option<Mark> {
        self.edit.as_ref().map(|(at, s)| self.mark(Shape::Text(*at, s.clone())))
    }

    fn mark(&self, shape: Shape) -> Mark {
        Mark { shape, color: COLORS[self.color], size: self.size }
    }

    fn inside(&self, p: Pt) -> Pt {
        pt(p.x.clamp(0.0, self.w - 1.0), p.y.clamp(0.0, self.h - 1.0))
    }

    // ---------------- мышь
    pub fn down(&mut self, p: Pt, double: bool) -> Act {
        let p = self.inside(p);
        if let Some(bar) = self.bar().filter(|b| b.area.has(p)) {
            return bar.at(p).map_or(Act::Nothing, |b| self.press(b));
        }
        if self.edit.is_some() {
            self.commit_text(); // щелчок мимо - текст готов
            return Act::Redraw;
        }
        let Some(sel) = self.sel else {
            self.drag = Drag::Select(p);
            return Act::Nothing;
        };
        if let Some(e) = self.edge_at(p) {
            self.drag = Drag::Edge(e, sel);
            return Act::Redraw;
        }
        if sel.has(p) {
            match self.tool {
                None if double => return Act::Done(None),
                None => self.drag = Drag::Move(p, sel),
                Some(Tool::Text) => self.edit = Some((p, String::new())),
                Some(t) => {
                    self.drag = Drag::Draw(p);
                    self.draft = Some(self.mark(match t {
                        Tool::Marker => Shape::Marker(vec![p]),
                        Tool::Arrow => Shape::Arrow(p, p),
                        Tool::Box => Shape::Box(Area::span(p, p)),
                        Tool::Oval => Shape::Oval(Area::span(p, p)),
                        Tool::Blur => Shape::Blur(Area::span(p, p)),
                        Tool::Pen | Tool::Text => Shape::Pen(vec![p]),
                    }));
                }
            }
            return Act::Redraw;
        }
        if self.drawn() {
            return Act::Nothing; // щелчок мимо не должен стирать нарисованное
        }
        self.sel = None;
        self.drag = Drag::Select(p);
        Act::Redraw
    }

    /// shift - ровно: квадрат, круг, стрелка по 45°
    pub fn moved(&mut self, p: Pt, shift: bool) -> Act {
        let p = self.inside(p);
        match self.drag {
            Drag::No => {
                let over = self.bar().and_then(|b| b.at(p));
                if over == self.hover {
                    return Act::Nothing;
                }
                self.hover = over;
            }
            Drag::Select(from) => {
                let a = Area::span(from, p);
                self.sel = Some(Area { r: a.r + 1.0, b: a.b + 1.0, ..a }); // пиксель под курсором входит
            }
            Drag::Move(from, was) => {
                let dx = (p.x - from.x).clamp(-was.l, self.w - was.r);
                let dy = (p.y - from.y).clamp(-was.t, self.h - was.b);
                self.sel = Some(Area { l: was.l + dx, t: was.t + dy, r: was.r + dx, b: was.b + dy });
            }
            Drag::Edge(e, was) => {
                let (mut a, mut b) = (pt(was.l, was.t), pt(was.r, was.b));
                if e.l {
                    a.x = p.x;
                }
                if e.t {
                    a.y = p.y;
                }
                if e.r {
                    b.x = p.x + 1.0;
                }
                if e.b {
                    b.y = p.y + 1.0;
                }
                let s = Area::span(a, b);
                self.sel = Some(Area { r: s.r.max(s.l + 1.0), b: s.b.max(s.t + 1.0), ..s });
            }
            Drag::Draw(from) => {
                let Some(m) = &mut self.draft else { return Act::Nothing };
                match &mut m.shape {
                    Shape::Pen(v) | Shape::Marker(v) => {
                        if v.last().is_some_and(|l| l.far(p) < 1.0) {
                            return Act::Nothing;
                        }
                        v.push(p);
                    }
                    Shape::Arrow(_, to) => *to = if shift { straight(from, p) } else { p },
                    Shape::Box(a) | Shape::Oval(a) => *a = Area::span(from, if shift { square(from, p) } else { p }),
                    Shape::Blur(a) => *a = Area::span(from, p),
                    Shape::Text(..) => {}
                }
            }
        }
        Act::Redraw
    }

    pub fn up(&mut self) -> Act {
        match std::mem::replace(&mut self.drag, Drag::No) {
            Drag::No => Act::Nothing,
            Drag::Draw(_) => {
                if let Some(m) = self.draft.take().filter(|m| !tiny(&m.shape)) {
                    self.add(m);
                }
                Act::Redraw
            }
            Drag::Select(_) => {
                self.sel = self.sel.filter(|a| a.w() >= MIN_SIDE && a.h() >= MIN_SIDE);
                if self.sel.is_some() { Act::Selected } else { Act::Redraw }
            }
            // просто щёлкнули по выделению - ничего не изменилось
            Drag::Move(_, was) | Drag::Edge(_, was) if self.sel == Some(was) => Act::Redraw,
            Drag::Move(..) | Drag::Edge(..) => {
                if self.drawn() { Act::Redraw } else { Act::Selected }
            }
        }
    }

    /// Правая кнопка: шаг назад - выделить заново, а выделения нет - закрыть
    pub fn right(&mut self) -> Act {
        if self.drawn() {
            return Act::Nothing;
        }
        if self.sel.is_none() && self.drag == Drag::No {
            return Act::Cancel;
        }
        self.clear();
        Act::Redraw
    }

    /// Колесо: толщина (up - от себя, толще)
    pub fn wheel(&mut self, up: bool) -> Act {
        let was = self.size;
        self.size = if up { (self.size + 1).min(SIZES - 1) } else { self.size.saturating_sub(1) };
        if self.size == was || self.sel.is_none() { Act::Nothing } else { Act::Redraw }
    }

    fn press(&mut self, b: Btn) -> Act {
        match b {
            Btn::Tool(t) => {
                self.commit_text();
                self.tool = (self.tool != Some(t)).then_some(t); // ещё раз тот же - отложить инструмент
            }
            Btn::Color(i) => self.color = i,
            Btn::Size(i) => self.size = i,
            Btn::Undo | Btn::Redo => {
                self.commit_text(); // печатали - «Отменить» убирает этот текст, «Вернуть» его вернёт
                self.key(if b == Btn::Undo { Key::Undo } else { Key::Redo });
            }
            Btn::Done => {
                self.commit_text();
                return Act::Done(None);
            }
            Btn::Close => return Act::Cancel,
        }
        Act::Redraw
    }

    // ---------------- клавиатура
    pub fn key(&mut self, k: Key) -> Act {
        if self.edit.is_some() {
            match k {
                Key::Enter { shift: true } => return self.typed('\n'),
                Key::Enter { shift: false } => self.commit_text(),
                Key::Back => {
                    if let Some((_, s)) = &mut self.edit {
                        s.pop();
                    }
                }
                Key::Esc => self.edit = None,
                Key::Pick(_) => return Act::Nothing, // буква придёт текстом (typed)
                Key::Copy | Key::Save => {
                    self.commit_text();
                    return self.key(k);
                }
                Key::Undo | Key::Redo | Key::All => return Act::Nothing,
            }
            return Act::Redraw;
        }
        match k {
            Key::Enter { .. } if self.sel.is_some() => Act::Done(None),
            Key::Copy if self.sel.is_some() => Act::Done(Some(ShotTo::Clipboard)),
            Key::Save if self.sel.is_some() => Act::Done(Some(ShotTo::File)),
            Key::Enter { .. } | Key::Copy | Key::Save | Key::Back => Act::Nothing,
            Key::Esc if self.drag != Drag::No => {
                // передумал посреди движения: выделение и пометки - как до него
                match self.drag {
                    Drag::Move(_, was) | Drag::Edge(_, was) => self.sel = Some(was),
                    Drag::Select(_) => self.sel = None,
                    _ => self.draft = None,
                }
                self.drag = Drag::No;
                Act::Redraw
            }
            // нарисованное одним Esc не теряется: сначала откладывается инструмент
            Key::Esc if self.tool.is_some() && self.drawn() => {
                self.tool = None;
                Act::Redraw
            }
            Key::Esc => Act::Cancel,
            Key::Undo => match self.marks.pop() {
                Some(m) => {
                    self.redo.push(m);
                    Act::Redraw
                }
                None => Act::Nothing,
            },
            Key::Redo => match self.redo.pop() {
                Some(m) => {
                    self.marks.push(m);
                    Act::Redraw
                }
                None => Act::Nothing,
            },
            Key::All if self.drawn() || self.drag != Drag::No => Act::Nothing,
            Key::All => {
                self.sel = Some(Area::new(0.0, 0.0, self.w, self.h));
                Act::Selected
            }
            Key::Pick(_) if self.sel.is_none() || self.drag != Drag::No => Act::Nothing,
            Key::Pick(t) => self.press(Btn::Tool(t)),
        }
    }

    /// Буква для печатаемого текста
    pub fn typed(&mut self, c: char) -> Act {
        match &mut self.edit {
            Some((_, s)) if c == '\n' || !c.is_control() => {
                s.push(c);
                Act::Redraw
            }
            _ => Act::Nothing,
        }
    }

    fn commit_text(&mut self) {
        if let Some(m) = self.typing().filter(|m| !tiny(&m.shape)) {
            self.add(m);
        }
        self.edit = None;
    }

    fn add(&mut self, m: Mark) {
        self.marks.push(m);
        self.redo.clear();
    }

    // ---------------- где что
    /// Края выделения под точкой: угол - два края
    fn edge_at(&self, p: Pt) -> Option<Edges> {
        let s = self.sel?;
        let d = 7.0 * self.scale;
        if !s.grow(d).has(p) {
            return None;
        }
        let near = |a: f32, b: f32| (a - b).abs() <= d;
        // у маленького выделения края рядом: берётся тот, на чьей половине точка
        let m = s.mid();
        let e = Edges {
            l: near(p.x, s.l) && p.x <= m.x,
            r: near(p.x, s.r) && p.x > m.x,
            t: near(p.y, s.t) && p.y <= m.y,
            b: near(p.y, s.b) && p.y > m.y,
        };
        (e != Edges::default()).then_some(e)
    }

    pub fn pointer(&self, p: Pt) -> Pointer {
        let by_edges = |e: Edges| match (e.l || e.r, e.t || e.b) {
            (true, true) if (e.l && e.t) || (e.r && e.b) => Pointer::Down,
            (true, true) => Pointer::Up,
            (true, false) => Pointer::Horizontal,
            _ => Pointer::Vertical,
        };
        match self.drag {
            Drag::Move(..) => return Pointer::Move,
            Drag::Edge(e, _) => return by_edges(e),
            Drag::Select(_) | Drag::Draw(_) => return Pointer::Cross,
            Drag::No => {}
        }
        if let Some(bar) = self.bar().filter(|b| b.area.has(p)) {
            return if bar.at(p).is_some() { Pointer::Hand } else { Pointer::Arrow };
        }
        if let Some(e) = self.edge_at(p) {
            return by_edges(e);
        }
        match (self.sel, self.tool) {
            (Some(s), None) if s.has(p) => Pointer::Move,
            (Some(s), Some(Tool::Text)) if s.has(p) => Pointer::Text,
            (Some(s), _) if !s.has(p) && self.drawn() => Pointer::Arrow,
            _ => Pointer::Cross,
        }
    }

    /// Восемь ручек: углы и середины сторон
    pub fn handles(&self) -> Vec<Pt> {
        let Some(s) = self.sel else { return vec![] };
        let m = s.mid();
        [(s.l, s.t), (m.x, s.t), (s.r, s.t), (s.r, m.y), (s.r, s.b), (m.x, s.b), (s.l, s.b), (s.l, m.y)].map(|(x, y)| pt(x, y)).to_vec()
    }

    /// Панель: под выделением, посередине (справа «Закрыть» теснился у угла выделения - просьба человека 2026-12-27); не влезла - над ним, а выделен почти весь монитор - внутри, снизу
    pub fn bar(&self) -> Option<Bar> {
        let s = self.sel.filter(|_| !self.sizing())?;
        const PAD: f32 = 6.0;
        const SEP: f32 = 13.0;
        const EDGE: f32 = 8.0;
        // ширина кнопки и сами кнопки, при масштабе 100 %
        let groups: [(f32, Vec<Btn>); 5] = [
            (34.0, TOOLS.map(Btn::Tool).to_vec()),
            (26.0, (0..COLORS.len()).map(Btn::Color).collect()),
            (28.0, (0..SIZES).map(Btn::Size).collect()),
            (34.0, vec![Btn::Undo, Btn::Redo]),
            (34.0, vec![Btn::Done, Btn::Close]),
        ];
        let width = 2.0 * PAD + groups.iter().map(|(w, v)| w * v.len() as f32).sum::<f32>() + SEP * (groups.len() - 1) as f32;
        let k = self.scale.min(self.w / (width + 2.0 * EDGE)); // узкий монитор с крупным масштабом: «Готово» ушло бы за край
        let (pad, height, sep, gap, edge, width) = (PAD * k, 46.0 * k, SEP * k, 10.0 * k, EDGE * k, width * k);
        let x = (s.mid().x - width / 2.0).min(self.w - width - edge).max(edge).round();
        let below = s.b + gap;
        let above = s.t - gap - height;
        let y = if below + height <= self.h - edge {
            below
        } else if above >= edge {
            above
        } else {
            s.b.min(self.h) - gap - height
        }
        .round();
        let (mut items, mut seps, mut at) = (vec![], vec![], x + pad);
        for (i, (w, v)) in groups.iter().enumerate() {
            if i > 0 {
                seps.push(at + sep / 2.0);
                at += sep;
            }
            for b in v {
                items.push((*b, Area::new(at, y + pad, at + w * k, y + height - pad)));
                at += w * k;
            }
        }
        Some(Bar { area: Area::new(x, y, x + width, y + height), items, seps, k })
    }
}

/// Конец стрелки, если вести ровно: ближайшее из восьми направлений
fn straight(from: Pt, to: Pt) -> Pt {
    let step = std::f32::consts::FRAC_PI_4;
    let a = ((to.y - from.y).atan2(to.x - from.x) / step).round() * step;
    let d = from.far(to);
    pt(from.x + a.cos() * d, from.y + a.sin() * d)
}

/// Угол квадрата по большей стороне
fn square(from: Pt, to: Pt) -> Pt {
    let d = (to.x - from.x).abs().max((to.y - from.y).abs());
    pt(from.x + d.copysign(to.x - from.x), from.y + d.copysign(to.y - from.y))
}

/// Случайный щелчок, а не пометка. Точка пером или маркером - пометка
fn tiny(s: &Shape) -> bool {
    match s {
        Shape::Pen(v) | Shape::Marker(v) => v.is_empty(),
        Shape::Arrow(a, b) => a.far(*b) < 3.0,
        Shape::Box(a) | Shape::Oval(a) | Shape::Blur(a) => a.w() < 3.0 && a.h() < 3.0,
        Shape::Text(_, s) => s.trim().is_empty(),
    }
}


// ================================================ // ПИКСЕЛИ
/// Вырезать область из кадра - те же пиксели, без пересчёта
pub fn crop(f: &Frame, a: Area) -> Frame {
    // `as usize` сам превращает отрицательное в 0
    let (l, t) = ((a.l as usize).min(f.width as usize), (a.t as usize).min(f.height as usize));
    let (r, b) = ((a.r as usize).clamp(l, f.width as usize), (a.b as usize).clamp(t, f.height as usize));
    let row = f.width as usize * 4;
    let mut rgba = Vec::with_capacity((r - l) * (b - t) * 4);
    for y in t..b {
        rgba.extend_from_slice(&f.rgba[y * row + l * 4..y * row + r * 4]);
    }
    Frame { width: (r - l) as u32, height: (b - t) as u32, rgba }
}

/// Мозаика: каждый квадрат n×n - один пиксель среднего цвета. Растянутая обратно без сглаживания, она и есть мозаика
pub fn mosaic(f: &Frame, n: u32) -> Frame {
    let (w, h, n) = (f.width as usize, f.height as usize, n.max(1) as usize);
    let (mw, mh) = (w.div_ceil(n), h.div_ceil(n));
    let mut rgba = Vec::with_capacity(mw * mh * 4);
    for my in 0..mh {
        for mx in 0..mw {
            let (mut sum, mut count) = ([0u32; 3], 0u32);
            for y in my * n..((my + 1) * n).min(h) {
                for px in f.rgba[(y * w + mx * n) * 4..(y * w + ((mx + 1) * n).min(w)) * 4].chunks_exact(4) {
                    for c in 0..3 {
                        sum[c] += px[c] as u32;
                    }
                    count += 1;
                }
            }
            rgba.extend_from_slice(&[(sum[0] / count) as u8, (sum[1] / count) as u8, (sum[2] / count) as u8, 255]);
        }
    }
    Frame { width: mw as u32, height: mh as u32, rgba }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn ed() -> Editor {
        Editor::new(1000, 800, 1.0)
    }

    fn drag(e: &mut Editor, a: (f32, f32), b: (f32, f32)) -> Act {
        e.down(pt(a.0, a.1), false);
        e.moved(pt(b.0, b.1), false);
        e.up()
    }

    fn selected() -> Editor {
        let mut e = ed();
        assert_eq!(drag(&mut e, (100.0, 100.0), (499.0, 299.0)), Act::Selected);
        e
    }

    fn click(e: &mut Editor, b: Btn) -> Act {
        let at = e.bar().unwrap().items.iter().find(|(x, _)| *x == b).unwrap().1.mid();
        let act = e.down(at, false);
        e.up();
        act
    }

    #[test]
    fn selects_in_any_direction() {
        let mut e = ed();
        assert_eq!(drag(&mut e, (499.0, 299.0), (100.0, 100.0)), Act::Selected);
        assert_eq!(e.sel, Some(Area::new(100.0, 100.0, 500.0, 300.0))); // пиксель под курсором входит
        // весь монитор - от угла до угла, курсор дальше края не считается
        let mut e = ed();
        drag(&mut e, (0.0, 0.0), (5000.0, 5000.0));
        assert_eq!(e.sel, Some(Area::new(0.0, 0.0, 1000.0, 800.0)));
        // просто щелчок - не выделение
        let mut e = ed();
        assert_eq!(drag(&mut e, (50.0, 50.0), (51.0, 51.0)), Act::Redraw);
        assert_eq!(e.sel, None);
        assert!(e.bar().is_none());
    }

    #[test]
    fn moves_and_resizes() {
        let mut e = selected();
        // без инструмента выделение двигается, но не за край монитора
        assert_eq!(drag(&mut e, (300.0, 200.0), (-900.0, 210.0)), Act::Selected);
        assert_eq!(e.sel, Some(Area::new(0.0, 110.0, 400.0, 310.0)));
        // правый край - через левый: стороны меняются местами
        let mut e = selected();
        drag(&mut e, (500.0, 200.0), (49.0, 200.0));
        assert_eq!(e.sel, Some(Area::new(50.0, 100.0, 100.0, 300.0)));
        // угол тянет две стороны
        let mut e = selected();
        assert_eq!(e.pointer(pt(100.0, 100.0)), Pointer::Down);
        drag(&mut e, (100.0, 100.0), (150.0, 120.0));
        assert_eq!(e.sel, Some(Area::new(150.0, 120.0, 500.0, 300.0)));
        // щелчок без движения ничего не меняет и буфер обмена не трогает
        assert_eq!(drag(&mut e, (300.0, 200.0), (300.0, 200.0)), Act::Redraw);
    }

    #[test]
    fn draws_undoes_and_redoes() {
        let mut e = selected();
        assert_eq!(click(&mut e, Btn::Tool(Tool::Arrow)), Act::Redraw);
        assert_eq!(drag(&mut e, (150.0, 150.0), (250.0, 200.0)), Act::Redraw);
        assert_eq!(e.marks, vec![Mark { shape: Shape::Arrow(pt(150.0, 150.0), pt(250.0, 200.0)), color: COLORS[0], size: 1 }]);
        // случайный щелчок стрелкой пометки не оставляет, а пером - точку
        drag(&mut e, (150.0, 150.0), (150.0, 150.0));
        assert_eq!(e.marks.len(), 1);
        e.key(Key::Pick(Tool::Pen));
        click(&mut e, Btn::Color(4));
        drag(&mut e, (200.0, 200.0), (200.0, 200.0));
        assert_eq!(e.marks[1], Mark { shape: Shape::Pen(vec![pt(200.0, 200.0)]), color: COLORS[4], size: 1 });
        assert_eq!(e.key(Key::Undo), Act::Redraw);
        assert_eq!((e.marks.len(), e.can_redo()), (1, true));
        assert_eq!(e.key(Key::Redo), Act::Redraw);
        assert_eq!(e.marks.len(), 2);
        // новая пометка после отмены - возвращать больше нечего
        e.key(Key::Undo);
        drag(&mut e, (210.0, 210.0), (260.0, 260.0));
        assert!(!e.can_redo());
        assert_eq!(e.key(Key::Redo), Act::Nothing);
    }

    #[test]
    fn shift_keeps_it_even() {
        let mut e = selected();
        e.key(Key::Pick(Tool::Box));
        e.down(pt(200.0, 200.0), false);
        e.moved(pt(250.0, 190.0), true);
        assert_eq!(e.draft.as_ref().unwrap().shape, Shape::Box(Area::new(200.0, 150.0, 250.0, 200.0)));
        e.up();
        e.key(Key::Pick(Tool::Arrow));
        e.down(pt(200.0, 200.0), false);
        e.moved(pt(260.0, 204.0), true);
        let Shape::Arrow(_, to) = e.draft.as_ref().unwrap().shape else { panic!() };
        assert!((to.y - 200.0).abs() < 0.01 && to.x > 259.0, "{to:?}");
    }

    #[test]
    fn types_text() {
        let mut e = selected();
        e.key(Key::Pick(Tool::Text));
        e.down(pt(150.0, 150.0), false);
        e.up();
        assert_eq!(e.key(Key::Pick(Tool::Pen)), Act::Nothing); // P - это буква, а не инструмент
        for c in "Привет".chars() {
            assert_eq!(e.typed(c), Act::Redraw);
        }
        assert_eq!(e.typed('\u{8}'), Act::Nothing); // Backspace приходит и буквой - её не печатаем
        e.key(Key::Back);
        e.key(Key::Enter { shift: true });
        e.typed('!');
        assert_eq!(e.key(Key::Enter { shift: false }), Act::Redraw); // текст готов, окно не закрылось
        assert_eq!(e.marks[0].shape, Shape::Text(pt(150.0, 150.0), "Приве\n!".into()));
        assert_eq!(e.key(Key::Enter { shift: false }), Act::Done(None));
        // пустой текст не остаётся, Esc убирает недописанный
        e.down(pt(160.0, 160.0), false);
        e.down(pt(170.0, 170.0), false);
        assert_eq!((e.marks.len(), e.edit.is_none()), (1, true));
        e.down(pt(160.0, 160.0), false);
        e.typed('x');
        assert_eq!(e.key(Key::Esc), Act::Redraw);
        assert_eq!((e.marks.len(), e.edit.is_none()), (1, true));
        // «Готово» забирает и недописанное
        e.down(pt(160.0, 160.0), false);
        e.typed('y');
        assert_eq!(click(&mut e, Btn::Done), Act::Done(None));
        assert_eq!(e.marks.len(), 2);
    }

    #[test]
    fn undo_button_works_while_typing() {
        let mut e = selected();
        e.key(Key::Pick(Tool::Arrow));
        drag(&mut e, (150.0, 150.0), (250.0, 200.0));
        e.key(Key::Pick(Tool::Text));
        // ещё ничего не напечатали - уходит стрелка
        e.down(pt(300.0, 150.0), false);
        e.up();
        assert_eq!(click(&mut e, Btn::Undo), Act::Redraw);
        assert_eq!((e.marks.len(), e.edit.is_none(), e.can_undo()), (0, true, false));
        click(&mut e, Btn::Redo);
        // напечатали - сначала уходит текст, и его можно вернуть
        e.down(pt(300.0, 150.0), false);
        e.up();
        e.typed('ы');
        click(&mut e, Btn::Undo);
        assert_eq!((e.marks.len(), e.can_redo()), (1, true));
        click(&mut e, Btn::Redo);
        assert_eq!(e.marks[1].shape, Shape::Text(pt(300.0, 150.0), "ы".into()));
    }

    #[test]
    fn same_picture_goes_to_the_clipboard_once() {
        assert_eq!([ShotTo::File, ShotTo::Clipboard, ShotTo::Both].map(|to| left(to, true)), [Some(ShotTo::File), None, Some(ShotTo::File)]);
        // положить не вышло - «Готово» попробует ещё раз
        assert_eq!([ShotTo::File, ShotTo::Clipboard, ShotTo::Both].map(|to| left(to, false)), [Some(ShotTo::File), Some(ShotTo::Clipboard), Some(ShotTo::Both)]);
    }

    #[test]
    fn drawing_is_not_lost_by_accident() {
        let mut e = selected();
        e.key(Key::Pick(Tool::Box));
        drag(&mut e, (150.0, 150.0), (250.0, 250.0));
        let sel = e.sel;
        assert_eq!(drag(&mut e, (700.0, 700.0), (900.0, 750.0)), Act::Nothing); // щелчок мимо
        assert_eq!(e.right(), Act::Nothing);
        assert_eq!(e.key(Key::All), Act::Nothing);
        assert_eq!((e.sel, e.marks.len()), (sel, 1));
        assert_eq!(e.key(Key::Esc), Act::Redraw); // первый Esc только откладывает инструмент
        assert_eq!(e.key(Key::Esc), Act::Cancel);
        // без пометок: мимо - новое выделение, правая кнопка - сначала
        let mut e = selected();
        assert_eq!(drag(&mut e, (700.0, 500.0), (799.0, 549.0)), Act::Selected);
        assert_eq!(e.sel, Some(Area::new(700.0, 500.0, 800.0, 550.0)));
        assert_eq!(e.right(), Act::Redraw);
        assert_eq!(e.sel, None);
        assert_eq!(e.right(), Act::Cancel);
    }

    #[test]
    fn esc_cancels_the_drag_first() {
        let mut e = selected();
        let was = e.sel;
        e.down(pt(500.0, 300.0), false);
        e.moved(pt(700.0, 600.0), false);
        assert_eq!(e.key(Key::Esc), Act::Redraw);
        assert_eq!(e.sel, was);
        assert_eq!(e.up(), Act::Nothing);
        assert_eq!(e.key(Key::Esc), Act::Cancel);
    }

    #[test]
    fn finishes() {
        let mut e = ed();
        assert_eq!(e.key(Key::Enter { shift: false }), Act::Nothing); // нечего забирать
        assert_eq!(e.key(Key::All), Act::Selected);
        assert_eq!(e.sel, Some(Area::new(0.0, 0.0, 1000.0, 800.0)));
        assert_eq!(e.key(Key::Copy), Act::Done(Some(ShotTo::Clipboard)));
        assert_eq!(e.key(Key::Save), Act::Done(Some(ShotTo::File)));
        let mut e = selected();
        assert_eq!(e.down(pt(300.0, 200.0), true), Act::Done(None)); // двойной щелчок
        // с инструментом двойной щелчок - это рисование
        let mut e = selected();
        e.key(Key::Pick(Tool::Pen));
        assert_eq!(e.down(pt(300.0, 200.0), true), Act::Redraw);
    }

    #[test]
    fn bar_stays_on_the_monitor() {
        for scale in [1.0, 1.5, 2.0] {
            let mut e = Editor::new(3840, 2160, scale);
            let sels = [(0.0, 0.0, 50.0, 50.0), (3700.0, 2100.0, 3840.0, 2160.0), (0.0, 0.0, 3840.0, 2160.0), (1000.0, 0.0, 1500.0, 2160.0), (1000.0, 500.0, 2500.0, 900.0)];
            for (l, t, r, b) in sels {
                e.sel = Some(Area::new(l, t, r, b));
                let bar = e.bar().unwrap();
                assert!(bar.area.l >= 0.0 && bar.area.t >= 0.0 && bar.area.r <= 3840.0 && bar.area.b <= 2160.0, "{scale} {:?} {:?}", e.sel, bar.area);
                assert!(bar.items.iter().all(|(_, a)| a.l >= bar.area.l && a.r <= bar.area.r));
                assert_eq!((bar.items.len(), bar.seps.len()), (7 + 7 + 3 + 2 + 2, 4));
                // кнопки не налезают друг на друга
                assert!(bar.items.windows(2).all(|w| w[0].1.r <= w[1].1.l + 0.01));
            }
        }
    }

    // Стоящий на боку Full HD при 175 %: панель шире экрана - вся становится мельче
    #[test]
    fn bar_fits_a_narrow_monitor() {
        let mut e = Editor::new(1080, 1920, 1.75);
        for (l, r) in [(0.0, 60.0), (300.0, 700.0), (1000.0, 1080.0)] {
            e.sel = Some(Area::new(l, 500.0, r, 900.0));
            let bar = e.bar().unwrap();
            assert!(bar.k < 1.75 && bar.area.l >= 0.0 && bar.area.r <= 1080.0, "{bar:?}");
            assert!(bar.items.iter().all(|(_, a)| a.l >= bar.area.l && a.r <= bar.area.r));
            assert_eq!(bar.at(bar.items.last().unwrap().1.mid()), Some(Btn::Close));
        }
    }

    #[test]
    fn bar_is_centered_under_the_selection() {
        let mut e = Editor::new(3840, 2160, 1.5);
        for (l, r) in [(1000.0, 2800.0), (1800.0, 1900.0)] {
            e.sel = Some(Area::new(l, 500.0, r, 900.0)); // шире панели и уже неё
            let bar = e.bar().unwrap().area;
            assert!((bar.mid().x - (l + r) / 2.0).abs() <= 1.0 && bar.t > 900.0, "{bar:?}");
        }
    }

    #[test]
    fn bar_buttons_work_where_drawn() {
        let mut e = selected();
        assert_eq!(e.moved(e.bar().unwrap().items[0].1.mid(), false), Act::Redraw);
        assert_eq!(e.hover, Some(Btn::Tool(Tool::Pen)));
        assert_eq!(e.pointer(e.bar().unwrap().items[0].1.mid()), Pointer::Hand);
        click(&mut e, Btn::Tool(Tool::Blur));
        assert_eq!(e.tool, Some(Tool::Blur));
        click(&mut e, Btn::Tool(Tool::Blur)); // ещё раз - отложить
        assert_eq!(e.tool, None);
        click(&mut e, Btn::Size(2));
        assert_eq!(e.size, 2);
        assert_eq!(e.wheel(true), Act::Nothing);
        assert_eq!(e.wheel(false), Act::Redraw);
        assert_eq!(e.size, 1);
        assert_eq!(click(&mut e, Btn::Close), Act::Cancel);
    }

    #[test]
    fn crops_exact_pixels() {
        let f = Frame { width: 4, height: 3, rgba: (0..48).collect() };
        let c = crop(&f, Area::new(1.0, 1.0, 3.0, 3.0));
        assert_eq!((c.width, c.height), (2, 2));
        assert_eq!(c.rgba, [(20..28).collect::<Vec<u8>>(), (36..44).collect()].concat());
        assert_eq!(crop(&f, Area::new(0.0, 0.0, 9.0, 9.0)), f);
    }

    #[test]
    fn mosaic_averages_blocks() {
        // 3x1 при n = 2: пара пикселей и остаток
        let f = Frame { width: 3, height: 1, rgba: vec![0, 10, 20, 255, 100, 30, 40, 255, 7, 8, 9, 255] };
        let m = mosaic(&f, 2);
        assert_eq!((m.width, m.height), (2, 1));
        assert_eq!(m.rgba, [50, 20, 30, 255, 7, 8, 9, 255]);
    }
}
