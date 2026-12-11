use crate::map::{self, Color, PALETTE, Raster, Rgb, TEXT_CELL_HEIGHT, TEXT_CELL_WIDTH};

use super::RESET;

pub(super) fn map_ink(color: Color) -> Rgb {
    match color {
        map::LAND => (112, 174, 179),
        map::SURROUNDINGS => (34, 51, 66),
        _ => PALETTE[color as usize],
    }
}

pub(super) const QUADRANTS: [char; 16] = [
    ' ', '▘', '▝', '▀', '▖', '▌', '▞', '▛', '▗', '▚', '▐', '▜', '▄', '▙', '▟', '█',
];
pub(super) const SAMPLES_PER_QUADRANT: u16 = (TEXT_CELL_WIDTH * TEXT_CELL_HEIGHT / 4) as u16;

fn average(colors: impl Iterator<Item = Rgb>) -> Rgb {
    let (mut red, mut green, mut blue, mut count) = (0u16, 0u16, 0u16, 0u16);
    for (r, g, b) in colors {
        red += u16::from(r);
        green += u16::from(g);
        blue += u16::from(b);
        count += 1;
    }
    (
        (red / count) as u8,
        (green / count) as u8,
        (blue / count) as u8,
    )
}

fn distance((r, g, b): Rgb, (red, green, blue): Rgb) -> u32 {
    let squared = |a: u8, b: u8| u32::from(a.abs_diff(b)).pow(2);
    squared(r, red) + squared(g, green) + squared(b, blue)
}

fn color_quadrants(quadrants: [Rgb; 4]) -> (char, Rgb, Rgb) {
    let first = quadrants[0];
    if quadrants[1..].iter().all(|&color| color == first) {
        return (' ', first, first);
    }
    // Each glyph can use two inks. Score each distinct partition of the
    // four quarters against their sampled colors.
    let mut best = (u32::MAX, 0, first, first);
    for mask in 1..8 {
        let group = |i| usize::from(mask & (1usize << i) != 0);
        let cluster = |index| average((0..4).filter(|&i| group(i) == index).map(|i| quadrants[i]));
        let colors = [cluster(0), cluster(1)];
        let error = (0..4)
            .map(|i| distance(quadrants[i], colors[group(i)]))
            .sum();
        if error < best.0 {
            best = (error, mask, colors[1], colors[0]);
        }
    }
    (QUADRANTS[best.1], best.2, best.3)
}

fn marker_glyph(marker: Color, colors: bool) -> char {
    match marker {
        map::ASSUMED_EPICENTER => map::plain(marker),
        map::EPICENTER if colors => '✚',
        map::EPICENTER => '+',
        _ => '●',
    }
}

pub(super) fn text_cell(
    pixels: [[Color; SAMPLES_PER_QUADRANT as usize]; 4],
    marker: Option<Color>,
    colors: bool,
) -> (char, Rgb, Rgb) {
    let sea = PALETTE[map::SEA as usize];
    if let Some(marker) = marker {
        let glyph = marker_glyph(marker, colors);
        let land = pixels.iter().flatten().filter(|&&p| p >= map::LAND).count();
        let paper = if land >= usize::from(SAMPLES_PER_QUADRANT * 2) {
            PALETTE[map::LAND as usize]
        } else {
            sea
        };
        return (glyph, map_ink(marker), paper);
    }
    if colors {
        return color_quadrants(pixels.map(|quarter| average(quarter.into_iter().map(map_ink))));
    }
    if let Some(coast) = pixels
        .iter()
        .flatten()
        .copied()
        .filter(|&pixel| pixel >= map::TSUNAMI_FORECAST)
        .max()
    {
        return (map::plain(coast), sea, sea);
    }

    let mut warning = false;
    let mut land = 0;
    let mut mask = 0;
    let mut surroundings = 0;
    for (i, quarter) in pixels.into_iter().enumerate() {
        let mut filled = 0;
        for color in quarter {
            match color {
                map::SEA => {}
                map::SURROUNDINGS => surroundings += 1,
                _ => {
                    filled += 1;
                    warning |= color == map::WARNING;
                }
            }
        }
        land += filled;
        if filled >= SAMPLES_PER_QUADRANT / 2 {
            mask |= 1 << i;
        }
    }
    let glyph = if warning {
        map::plain(map::WARNING)
    } else if mask != 0 {
        QUADRANTS[mask]
    } else if land != 0 {
        '·'
    } else if surroundings >= SAMPLES_PER_QUADRANT {
        '░'
    } else {
        ' '
    };
    (glyph, sea, sea)
}

const BRAILLE_DOTS: [u8; 8] = [1, 8, 2, 16, 4, 32, 64, 128];
const BRAILLE_FOREIGN: Rgb = (76, 101, 112);
const LAST_REGION: Color = map::STATION - 1;

fn braille_glyph(dots: u8) -> char {
    if dots == 0 {
        ' '
    } else {
        char::from_u32(0x2800 + u32::from(dots)).unwrap()
    }
}

pub(super) fn braille_marker(marker: Color) -> (char, Rgb, Rgb) {
    let background = if marker == map::ASSUMED_EPICENTER {
        (225, 203, 255)
    } else {
        map_ink(marker)
    };
    (marker_glyph(marker, false), map_ink(map::SEA), background)
}

pub(super) fn braille_cell(
    pixels: [[Color; 4]; 8],
    waves: [Color; 8],
    marker: Option<Color>,
    colors: bool,
) -> (char, Rgb, Rgb) {
    if let Some(marker) = marker {
        return braille_marker(marker);
    }
    let sea = map_ink(map::SEA);
    let mut land = 0;
    let mut small_islands = 0;
    let mut surrounding = 0;
    let mut domestic_samples = 0;
    let mut foreign_samples = 0;
    let mut features = [0u8; PALETTE.len()];
    let mut region_samples = [0u8; (LAST_REGION - map::REGION + 1) as usize];
    let mut uncolored = 0;
    for (samples, dot) in pixels.into_iter().zip(BRAILLE_DOTS) {
        let mut domestic = 0;
        let mut foreign = 0;
        for color in samples {
            match color {
                map::SEA => {}
                map::SURROUNDINGS => foreign += 1,
                map::LAND => {
                    domestic += 1;
                    uncolored += 1;
                }
                map::REGION..=LAST_REGION => {
                    domestic += 1;
                    region_samples[(color - map::REGION) as usize] += 1;
                }
                map::WARNING => {
                    domestic += 1;
                    features[color as usize] |= dot;
                }
                _ => {
                    features[color as usize] |= dot;
                }
            }
        }
        domestic_samples += domestic;
        foreign_samples += foreign;
        if domestic >= 2 {
            land |= dot;
        } else if domestic == 1 {
            small_islands |= dot;
        }
        if foreign >= 2 {
            surrounding |= dot;
        }
    }
    if land == 0 {
        land = small_islands;
    }
    let paper = if domestic_samples >= 16 {
        PALETTE[map::LAND as usize]
    } else if foreign_samples >= 16 {
        PALETTE[map::SURROUNDINGS as usize]
    } else {
        sea
    };
    if let Some(wave) = waves.into_iter().max().filter(|&wave| wave != map::SEA) {
        let wave_dots = waves
            .into_iter()
            .zip(BRAILLE_DOTS)
            .fold(
                0,
                |mask, (color, dot)| {
                    if color == wave { mask | dot } else { mask }
                },
            );
        let terrain = land | surrounding;
        // Preserve the coast's silhouette in mixed cells. Over solid ground,
        // the background carries the land color and the dots trace the wave.
        let (glyph, background) = match (colors, terrain) {
            (false, 0 | u8::MAX) => (map::plain(wave), sea),
            (true, u8::MAX) => (braille_glyph(wave_dots), paper),
            _ => (braille_glyph(terrain | wave_dots), sea),
        };
        return (glyph, map_ink(wave), background);
    }
    let coast = (map::TSUNAMI_FORECAST..=map::TSUNAMI_MAJOR_WARNING)
        .rev()
        .find(|&color| features[color as usize] != 0);
    let warning = (features[map::WARNING as usize] != 0).then_some(map::WARNING);
    if !colors {
        if let Some(feature) = coast.or(warning) {
            return (map::plain(feature), sea, sea);
        }
        surrounding &= 0x95;
    } else {
        if let Some(coast) = coast {
            return (braille_glyph(features[coast as usize]), map_ink(coast), sea);
        }
        // All the dots share one ink. Choose the dominant region color while
        // keeping the land mask and the same paper as uncolored cells.
        let region = region_samples
            .into_iter()
            .enumerate()
            .max_by_key(|&(_, count)| count)
            .filter(|&(_, count)| count != 0 && count >= uncolored)
            .map(|(index, _)| map::REGION + index as u8);
        if let Some(area) = warning.or(region) {
            return (braille_glyph(land), map_ink(area), sea);
        }
    }
    let (dots, ink) = if land != 0 {
        (land, map_ink(map::LAND))
    } else {
        (surrounding, BRAILLE_FOREIGN)
    };
    (braille_glyph(dots), ink, sea)
}

pub(super) fn text_row(out: &mut String, raster: &Raster, row: usize, colors: bool, braille: bool) {
    let mut foreground = None;
    let mut background = None;
    let width = raster.width / TEXT_CELL_WIDTH;
    let offset = row * TEXT_CELL_HEIGHT * raster.width;
    let half_width = TEXT_CELL_WIDTH / 2;
    let half_height = TEXT_CELL_HEIGHT / 2;
    for (column, &marker) in raster.markers[row * width..][..width].iter().enumerate() {
        let index = |x, y| offset + y * raster.width + column * TEXT_CELL_WIDTH + x;
        let sample = |x, y| raster.pixels[index(x, y)];
        let (glyph, ink, paper) = if let Some(Some(label)) = raster.labels.get(row * width + column)
        {
            (
                label.glyph,
                map_ink(map::SEA),
                PALETTE[label.color as usize],
            )
        } else if braille {
            let dot_indices = std::array::from_fn(|dot| {
                let left = dot % 2 * 2;
                let top = dot / 2 * 2;
                std::array::from_fn(|point| index(left + point % 2, top + point / 2))
            });
            let dots = dot_indices.map(|indices| indices.map(|i| raster.pixels[i]));
            let waves = if raster.waves.is_empty() {
                [map::SEA; 8]
            } else {
                dot_indices
                    .map(|indices| indices.map(|i| raster.waves[i]).into_iter().max().unwrap())
            };
            braille_cell(dots, waves, marker, colors)
        } else {
            let pixels = std::array::from_fn(|quarter| {
                let left = quarter % 2 * half_width;
                let top = quarter / 2 * half_height;
                std::array::from_fn(|dot| sample(left + dot % half_width, top + dot / half_width))
            });
            text_cell(pixels, marker, colors)
        };
        if colors {
            if background != Some(paper) {
                map::rgb(out, paper, true);
                background = Some(paper);
            }
            if glyph != ' ' && foreground != Some(ink) {
                map::rgb(out, ink, false);
                foreground = Some(ink);
            }
        }
        out.push(glyph);
    }
    if colors {
        out.push_str(RESET);
    }
}
