//! The time left in a quiz with a time limit: a small label over the slide's top
//! corner, the node screen readers find it at, and when it is spoken.

use coursecraft_logic::{Player, QuizTimeLeft};
use egui::{Color32, CornerRadius, Pos2, Rect, Ui, Vec2, vec2};

use crate::access::{AccessNode, AccessRole, AccessTree};
use crate::design::SIZE_BODY;

/// Key of the quiz's node in the access tree.
const NODE_KEY: &str = "quiz-time";
/// How the key of a question's node starts; the slide id follows, so each question's time
/// is spoken when it first shows.
const QUESTION_KEY: &str = "question-time:";
/// How the key of the node starts that says a quiz can not be taken again; the slide id
/// follows, so each closed question says it.
const ATTEMPTS_KEY: &str = "quiz-attempts:";
/// Key of the node that stands for a covered slide.
const PAUSED_KEY: &str = "quiz-paused";
const MARGIN: f32 = 8.0;
const PADDING: Vec2 = vec2(10.0, 5.0);

fn clock_text(remaining_s: u64) -> String {
    let hours = remaining_s / 3600;
    let minutes = remaining_s / 60 % 60;
    let seconds = remaining_s % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// One time on screen: of the question or of the quiz. The text that the quiz has no
/// attempts left stands in the same place, as a time that is up.
struct Shown<'a> {
    key: String,
    label: &'a str,
    time: QuizTimeLeft,
}

impl Shown<'_> {
    fn value(&self) -> Option<String> {
        (!self.time.up).then(|| clock_text(self.time.remaining_s))
    }
}

/// The times to show, the question's first, and why the question is closed when it is not
/// for its time.
fn shown<'a>(player: &'a Player<'_>) -> Vec<Shown<'a>> {
    let course = player.course();
    let label = |time: &QuizTimeLeft, left: &'static str, up: &'static str| {
        course.chrome_string(if time.up { up } else { left })
    };
    let question = player.question_time_left().map(|time| Shown {
        key: format!(
            "{QUESTION_KEY}{}",
            player.current_slide().map_or("", |slide| slide.id.as_str())
        ),
        label: label(&time, "questionTime", "questionTimeUp"),
        time,
    });
    let quiz = player.quiz_time_left().map(|time| Shown {
        key: NODE_KEY.to_owned(),
        label: label(&time, "quizTime", "quizTimeUp"),
        time,
    });
    let time_up = [&question, &quiz]
        .into_iter()
        .flatten()
        .any(|shown| shown.time.up);
    let attempts = (!time_up && player.quiz_attempts_over()).then(|| Shown {
        key: format!(
            "{ATTEMPTS_KEY}{}",
            player.current_slide().map_or("", |slide| slide.id.as_str())
        ),
        label: course.chrome_string("noQuizAttempts"),
        time: QuizTimeLeft {
            remaining_s: 0,
            limit_s: 0,
            up: true,
        },
    });
    [question, quiz, attempts]
        .into_iter()
        .flatten()
        .filter(|shown| !shown.label.is_empty())
        .collect()
}

/// Paint the times under `top` in `area`, at the side a line ends. Returns its rect. It
/// takes no clicks.
pub(crate) fn draw(ui: &Ui, player: &Player<'_>, area: Rect, top: f32) -> Option<Rect> {
    let text = shown(player)
        .iter()
        .map(|shown| match shown.value() {
            Some(value) => format!("{}: {value}", shown.label),
            None => shown.label.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("\n");
    if text.is_empty() {
        return None;
    }
    let (bar, text_color, _) = crate::player_frame::bar_colors(player);
    let width = area.width() - 2.0 * (MARGIN + PADDING.x);
    if !area.is_finite() || !top.is_finite() || width < 1.0 {
        return None;
    }
    let galley = crate::text_layout::layout_with_text_language(
        ui.painter(),
        text,
        crate::player_frame::look::font(ui.ctx(), SIZE_BODY, false),
        text_color,
        width,
    );
    let size = galley.size() + 2.0 * PADDING;
    let x = if crate::chrome::player_is_rtl(player) {
        area.left() + MARGIN
    } else {
        area.right() - MARGIN - size.x
    };
    let rect = Rect::from_min_size(Pos2::new(x, top.max(area.top()) + MARGIN), size);
    if !rect.is_finite() {
        return None;
    }
    let painter = ui.painter_at(area);
    painter.rect_filled(rect, crate::player_frame::look::corner(ui.ctx(), 6), bar);
    painter.galley(rect.min + PADDING, galley, text_color);
    Some(rect)
}

/// The access nodes for the times: a timer while the clock runs, a text once it is up.
pub(crate) fn nodes(player: &Player<'_>, rect: Option<Rect>) -> Vec<AccessNode> {
    shown(player)
        .into_iter()
        .map(|shown| AccessNode {
            role: if shown.time.up {
                AccessRole::Text
            } else {
                AccessRole::Timer
            },
            label: shown.label.to_owned(),
            value: shown.value(),
            options: vec![
                ("seconds".to_owned(), shown.time.remaining_s.to_string()),
                ("limit".to_owned(), shown.time.limit_s.to_string()),
            ],
            key: shown.key,
            checked: None,
            pressed: None,
            expanded: None,
            hint: None,
            parent: None,
            labelled_by: None,
            described_by: None,
            radio_group: None,
            disabled: false,
            current: false,
            target: None,
            rect: rect.unwrap_or(Rect::NOTHING),
            screen: true,
            lang: None,
        })
        .collect()
}

/// What the card says: that the quiz is paused while the clock of one runs, or only that the
/// player is, for a question with a time limit of its own.
fn paused_text<'a>(player: &'a Player<'_>) -> &'a str {
    let quiz = player
        .state()
        .quiz_clocks
        .values()
        .any(|clock| clock.running);
    player
        .course()
        .chrome_string(if quiz { "quizPaused" } else { "questionPaused" })
}

/// Paint an opaque card over `area` while a quiz or a question with a time limit is paused,
/// so it cannot be read while the clock stands still.
pub(crate) fn cover(ui: &Ui, player: &Player<'_>, area: Rect) {
    if !area.is_finite() || !area.is_positive() {
        return;
    }
    let (bar, text_color, _) = crate::player_frame::bar_colors(player);
    let [r, g, b, _] = bar.to_srgba_unmultiplied();
    let painter = ui.painter_at(area);
    painter.rect_filled(area, CornerRadius::ZERO, Color32::from_rgb(r, g, b));
    let galley = crate::text_layout::layout_with_text_language(
        ui.painter(),
        paused_text(player).to_owned(),
        crate::player_frame::look::font(ui.ctx(), SIZE_BODY, false),
        text_color,
        (area.width() - 2.0 * MARGIN).max(1.0),
    );
    painter.galley(area.center() - 0.5 * galley.size(), galley, text_color);
}

/// The access node that stands for the covered slide.
pub(crate) fn paused_node(player: &Player<'_>, rect: Option<Rect>) -> AccessNode {
    AccessNode {
        key: PAUSED_KEY.to_owned(),
        role: AccessRole::Text,
        label: paused_text(player).to_owned(),
        value: None,
        options: Vec::new(),
        checked: None,
        pressed: None,
        expanded: None,
        hint: None,
        parent: None,
        labelled_by: None,
        described_by: None,
        radio_group: None,
        disabled: false,
        current: false,
        target: None,
        rect: rect.unwrap_or(Rect::NOTHING),
        screen: true,
        lang: None,
    }
}

pub(crate) fn is_paused(node: &AccessNode) -> bool {
    node.key == PAUSED_KEY
}

pub(crate) fn is_node(node: &AccessNode) -> bool {
    node.key == NODE_KEY || node.key.starts_with(QUESTION_KEY) || node.key.starts_with(ATTEMPTS_KEY)
}

fn number(node: &AccessNode, name: &str) -> u64 {
    node.options
        .iter()
        .find(|(key, _)| key == name)
        .and_then(|(_, text)| text.parse().ok())
        .unwrap_or(0)
}

/// Seconds left at which the time is spoken: half of a limit of two minutes or more,
/// five minutes, one minute and ten seconds.
fn passed_a_point(before: u64, now: u64, limit: u64) -> bool {
    let half = if limit >= 120 { limit / 2 } else { 0 };
    [half, 300, 60, 10]
        .into_iter()
        .any(|point| point > 0 && point < limit && before > point && now <= point)
}

/// What to say about the times: when one first shows, at the points of
/// [`passed_a_point`], and when it is up.
pub(crate) fn announcement(previous: Option<&AccessTree>, current: &AccessTree) -> Option<String> {
    current
        .nodes
        .iter()
        .filter(|node| is_node(node))
        .filter_map(|now| {
            let before =
                previous.and_then(|tree| tree.nodes.iter().find(|node| node.key == now.key));
            announce(before, now)
        })
        .reduce(|first, second| sentences(&first, &second))
}

fn announce(before: Option<&AccessNode>, now: &AccessNode) -> Option<String> {
    let up = now.role == AccessRole::Text;
    let speak = match before {
        None => true,
        Some(before) if up => before.role != AccessRole::Text,
        Some(before) => {
            before.role == AccessRole::Text
                || passed_a_point(
                    number(before, "seconds"),
                    number(now, "seconds"),
                    number(now, "limit"),
                )
        }
    };
    speak.then(|| match &now.value {
        Some(value) => format!("{}: {value}", now.label),
        None => now.label.clone(),
    })
}

/// `first` as a sentence another one follows.
pub(crate) fn sentence_before(first: &str) -> String {
    let first = first.trim_end();
    if first.ends_with(['.', '!', '?']) {
        format!("{first} ")
    } else {
        format!("{first}. ")
    }
}

/// `first` and `second` as two sentences.
fn sentences(first: &str, second: &str) -> String {
    sentence_before(first) + second.trim_start()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_reads_as_minutes_and_hours() {
        assert_eq!(clock_text(0), "0:00");
        assert_eq!(clock_text(65), "1:05");
        assert_eq!(clock_text(3600), "1:00:00");
        assert_eq!(clock_text(3725), "1:02:05");
    }

    #[test]
    fn the_time_is_spoken_at_few_points() {
        // Ten minutes: at half time (which is also five minutes), one minute, ten seconds.
        let spoken: Vec<u64> = (0..600)
            .rev()
            .filter(|now| passed_a_point(now + 1, *now, 600))
            .collect();
        assert_eq!(spoken, [300, 60, 10]);
        // Twenty minutes: half time and five minutes are apart.
        let spoken: Vec<u64> = (0..1200)
            .rev()
            .filter(|now| passed_a_point(now + 1, *now, 1200))
            .collect();
        assert_eq!(spoken, [600, 300, 60, 10]);
        // One minute: only the last ten seconds.
        let spoken: Vec<u64> = (0..60)
            .rev()
            .filter(|now| passed_a_point(now + 1, *now, 60))
            .collect();
        assert_eq!(spoken, [10]);
        // A slow frame that jumps over a point still speaks once.
        assert!(passed_a_point(70, 45, 600));
        assert!(!passed_a_point(45, 44, 600));
    }

    #[test]
    fn two_sentences_get_one_full_stop() {
        assert_eq!(
            sentences("Time left: 5:00", "Slide 2"),
            "Time left: 5:00. Slide 2"
        );
        assert_eq!(sentences("Time is up.", "Slide 2"), "Time is up. Slide 2");
    }
}
