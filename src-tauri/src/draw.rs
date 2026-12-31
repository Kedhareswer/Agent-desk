//! Turning what the AI asks to draw into mouse strokes.
//!
//! Every stroke is one press of the button, given as a list of points or as
//! a simple shape (line, rectangle, ellipse, arc), in pixels of the last
//! screenshot. Shapes are worked out here, so a round face is one short
//! line in the request instead of fifty guessed points. Pure, so it is
//! tested without a mouse; `uia::draw` moves the real cursor.

use serde_json::Value;

/// One press of the button: the points it goes through.
pub type Stroke = Vec<(f64, f64)>;

pub const MAX_STROKES: usize = 200;
/// Points after shapes and curves are worked out, over all strokes.
pub const MAX_POINTS: usize = 12_000;

fn numbers(v: &Value, n: usize) -> Option<Vec<f64>> {
    let list = v.as_array().filter(|a| a.len() == n)?;
    list.iter()
        .map(|x| x.as_f64().filter(|f| f.is_finite() && f.abs() < 20_000.0))
        .collect()
}

fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64, from: f64, to: f64) -> Stroke {
    // About one point every four pixels: round, but not thousands of points.
    let length = (to - from).abs().to_radians() * rx.max(ry);
    let n = (length / 4.0).ceil().clamp(12.0, 400.0) as usize;
    (0..=n)
        .map(|i| {
            let a = (from + (to - from) * i as f64 / n as f64).to_radians();
            (cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect()
}

/// A flowing line through the points (Catmull-Rom), starting and ending on
/// the first and last.
fn smooth(points: &[(f64, f64)]) -> Stroke {
    if points.len() < 3 {
        return points.to_vec();
    }
    let at = |i: isize| points[i.clamp(0, points.len() as isize - 1) as usize];
    let mut out = vec![points[0]];
    for i in 0..points.len() as isize - 1 {
        let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        let distance = ((c.0 - b.0).powi(2) + (c.1 - b.1).powi(2)).sqrt();
        let n = (distance / 5.0).ceil().clamp(1.0, 60.0) as usize;
        for s in 1..=n {
            let t = s as f64 / n as f64;
            let mix = |a: f64, b: f64, c: f64, d: f64| {
                0.5 * (2.0 * b
                    + (c - a) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
                    + (3.0 * b - a - 3.0 * c + d) * t * t * t)
            };
            out.push((mix(a.0, b.0, c.0, d.0), mix(a.1, b.1, c.1, d.1)));
        }
    }
    out
}

fn stroke(v: &Value) -> Option<Stroke> {
    if let Some(n) = v.get("line").and_then(|x| numbers(x, 4)) {
        return Some(vec![(n[0], n[1]), (n[2], n[3])]);
    }
    if let Some(n) = v.get("rect").and_then(|x| numbers(x, 4)) {
        let (l, t, r, b) = (n[0], n[1], n[2], n[3]);
        return Some(vec![(l, t), (r, t), (r, b), (l, b), (l, t)]);
    }
    if let Some(n) = v.get("ellipse").and_then(|x| numbers(x, 4)) {
        return (n[2] > 0.0 && n[3] > 0.0).then(|| ellipse(n[0], n[1], n[2], n[3], 0.0, 360.0));
    }
    if let Some(n) = v.get("arc").and_then(|x| numbers(x, 6)) {
        return (n[2] > 0.0 && n[3] > 0.0 && n[4] != n[5] && (n[5] - n[4]).abs() <= 360.0)
            .then(|| ellipse(n[0], n[1], n[2], n[3], n[4], n[5]));
    }
    let mut points: Stroke = v
        .get("points")?
        .as_array()?
        .iter()
        .map(|p| numbers(p, 2).map(|n| (n[0], n[1])))
        .collect::<Option<_>>()?;
    let on = |key: &str| v.get(key).and_then(Value::as_bool).unwrap_or(false);
    if on("closed") && points.len() > 2 {
        points.push(points[0]);
    }
    if on("smooth") {
        points = smooth(&points);
    }
    // One point is a dot.
    (!points.is_empty()).then_some(points)
}

/// The strokes of a `draw` call, or what is wrong with it.
pub fn strokes(v: &Value) -> Result<Vec<Stroke>, String> {
    let list = v
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or("Give the strokes to draw.")?;
    if list.len() > MAX_STROKES {
        return Err(format!("At most {MAX_STROKES} strokes at a time."));
    }
    let mut total = 0;
    let mut out = Vec::with_capacity(list.len());
    for (i, item) in list.iter().enumerate() {
        let s = stroke(item).ok_or_else(|| {
            format!(
                "Stroke {} is not one of points, line, rect, ellipse or arc with the right numbers.",
                i + 1
            )
        })?;
        total += s.len();
        if total > MAX_POINTS {
            return Err("That is too much for one drawing step. Split it up.".into());
        }
        out.push(s);
    }
    Ok(out)
}

/// The cursor positions between two points, at most `step` pixels apart,
/// ending on the second.
pub fn between(from: (i32, i32), to: (i32, i32), step: f64) -> Vec<(i32, i32)> {
    let (dx, dy) = (f64::from(to.0 - from.0), f64::from(to.1 - from.1));
    let n = ((dx * dx + dy * dy).sqrt() / step).ceil().max(1.0) as i32;
    (1..=n)
        .map(|i| {
            let t = f64::from(i) / f64::from(n);
            (
                from.0 + (dx * t).round() as i32,
                from.1 + (dy * t).round() as i32,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn shapes_become_closed_strokes_of_the_right_size() {
        let s = strokes(&json!([
            {"ellipse": [100, 100, 50, 30]},
            {"rect": [10, 20, 110, 70]},
            {"line": [0, 0, 5, 5]},
            {"arc": [100, 100, 40, 40, 0, 180]},
        ]))
        .unwrap();
        let near =
            |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01;
        assert!(near(s[0][0], (150.0, 100.0)) && near(*s[0].last().unwrap(), (150.0, 100.0)));
        assert!(s[0]
            .iter()
            .all(|p| (50.0..=150.0).contains(&p.0) && (70.0..=130.0).contains(&p.1)));
        assert_eq!(s[1].len(), 5);
        assert_eq!(s[1][0], s[1][4]);
        assert_eq!(s[2].len(), 2);
        // Screen y grows downwards: 0 to 180 degrees is the lower half (a smile).
        assert!(s[3].iter().all(|p| p.1 >= 99.99));
    }

    #[test]
    fn a_smooth_line_goes_through_its_points() {
        let raw = [(0.0, 0.0), (40.0, 30.0), (80.0, 0.0), (120.0, 30.0)];
        let s = &strokes(&json!([{"points": raw, "smooth": true}])).unwrap()[0];
        assert!(s.len() > 20);
        for p in raw {
            assert!(s
                .iter()
                .any(|q| (q.0 - p.0).abs() < 0.01 && (q.1 - p.1).abs() < 0.01));
        }
        let closed =
            &strokes(&json!([{"points": [[0,0],[9,0],[9,9]], "closed": true}])).unwrap()[0];
        assert_eq!(closed.first(), closed.last());
        assert_eq!(
            strokes(&json!([{"points": [[3, 4]]}])).unwrap()[0].len(),
            1,
            "a dot"
        );
    }

    #[test]
    fn nonsense_and_too_much_are_refused() {
        for bad in [
            json!([]),
            json!("circle"),
            json!([{"ellipse": [1, 2, 0, 5]}]),
            json!([{"line": [1, 2, 3]}]),
            json!([{"points": [[1, "x"]]}]),
            json!([{"points": []}]),
            json!([{"line": [0, 0, 1e9, 0]}]),
            json!([{}]),
        ] {
            assert!(strokes(&bad).is_err(), "{bad}");
        }
        let many: Vec<Value> = (0..201).map(|_| json!({"line": [0, 0, 1, 1]})).collect();
        assert!(strokes(&json!(many)).is_err());
    }

    #[test]
    fn the_cursor_moves_in_small_steps_and_ends_on_the_point() {
        let p = between((0, 0), (100, 0), 8.0);
        assert_eq!(p.last(), Some(&(100, 0)));
        assert!(p.windows(2).all(|w| w[1].0 - w[0].0 <= 9));
        assert_eq!(between((5, 5), (5, 5), 8.0), vec![(5, 5)]);
    }
}
