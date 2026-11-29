//! Раскладка игрушек на ёлке.

use crate::prelude::*;

pub(crate) fn ornament_positions(count: usize) -> Vec<(f64, f64)> {
    const DEFAULT: [(f64, f64); 20] = [
        (50.2, 18.3),
        (46.2, 27.9),
        (55.1, 28.7),
        (41.5, 38.1),
        (50.5, 38.5),
        (59.1, 38.6),
        (37.7, 49.8),
        (46.5, 50.3),
        (55.2, 50.5),
        (63.8, 50.7),
        (35.9, 60.4),
        (45.0, 61.0),
        (55.3, 61.1),
        (64.5, 61.6),
        (32.3, 72.5),
        (42.7, 73.2),
        (56.0, 73.6),
        (66.0, 73.3),
        (45.4, 85.2),
        (59.7, 85.5),
    ];
    if count == 20 {
        return DEFAULT.to_vec();
    }
    let row_capacity = [1usize, 2, 3, 4, 5, 6, 7, 7];
    let row_y = [17.5, 27.0, 36.5, 46.0, 55.5, 65.0, 74.5, 84.0];
    let mut remaining = count.min(35);
    let mut points = Vec::with_capacity(remaining);
    for (row, capacity) in row_capacity.iter().enumerate() {
        if remaining == 0 {
            break;
        }
        let columns = remaining.min(*capacity);
        let half_span = if columns <= 1 {
            0.0
        } else {
            5.0 + row as f64 * 1.9
        };
        for column in 0..columns {
            let offset = if columns <= 1 {
                0.0
            } else {
                (column as f64 / (columns - 1) as f64) * 2.0 - 1.0
            };
            points.push((50.0 + offset * half_span, row_y[row]));
        }
        remaining -= columns;
    }
    points
}
