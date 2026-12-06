use super::{
    Extent, Location, Map, P_WAVE, P_WAVE_OUTLINE, Raster, S_WAVE, S_WAVE_OUTLINE, SEA, project,
    travel_times,
};

// Constant-speed teaching model for the fictional demo.
const EARTH_RADIUS_KM: f64 = 6371.0;
const P_SPEED: f64 = 7.0;
const S_SPEED: f64 = 4.0;

fn surface_radius(speed: f64, seconds: f64, depth: f64) -> Option<f64> {
    let distance = speed * seconds;
    (distance > depth).then(|| (distance.powi(2) - depth.powi(2)).sqrt())
}

#[derive(Clone, Copy, PartialEq)]
pub struct Wavefront([Option<f64>; 2]);

impl Wavefront {
    pub fn demo(depth: u32, seconds: f64) -> Self {
        Self([P_SPEED, S_SPEED].map(|speed| surface_radius(speed, seconds, f64::from(depth))))
    }

    pub fn live(depth: u32, seconds: f64) -> Option<Self> {
        let radii = travel_times::radii(depth, seconds);
        radii.iter().any(Option::is_some).then_some(Self(radii))
    }
}

impl Raster {
    pub(super) fn draw_wavefront(
        &mut self,
        center: Location,
        wavefront: Wavefront,
        extent: Extent,
        mode: Map,
    ) {
        let outline = mode.image().map(|image| {
            let (width, height) = image.cell();
            (width.min(height) / 6).clamp(1, 3)
        });
        let size = (self.width, self.height);
        let pixels = if mode == Map::Braille {
            self.waves.resize(self.pixels.len(), SEA);
            self.waves.fill(SEA);
            &mut self.waves
        } else {
            &mut self.pixels
        };
        let (sin_lat, cos_lat) = center.lat.to_radians().sin_cos();
        let colors = [(P_WAVE, P_WAVE_OUTLINE), (S_WAVE, S_WAVE_OUTLINE)];
        for (radius, (color, outline_color)) in wavefront.0.into_iter().zip(colors) {
            let Some(radius) = radius else {
                continue;
            };
            let (sin_dist, cos_dist) = (radius / EARTH_RADIUS_KM).sin_cos();
            let point = |bearing: u16| {
                let (sin_bearing, cos_bearing) = f64::from(bearing).to_radians().sin_cos();
                let lat = (sin_lat * cos_dist + cos_lat * sin_dist * cos_bearing)
                    .clamp(-1.0, 1.0)
                    .asin();
                let lon = (sin_bearing * sin_dist * cos_lat).atan2(cos_dist - sin_lat * lat.sin());
                let (x, y) = project(Location {
                    lon: center.lon + lon.to_degrees(),
                    lat: lat.to_degrees(),
                });
                [
                    (x - extent.west) / extent.step,
                    (extent.north - y) / extent.step,
                ]
            };
            let mut from = point(0);
            for bearing in 1..=360 {
                let to = point(bearing);
                if let Some(outline) = outline {
                    Self::stroke_line(pixels, size, from, to, outline, outline_color);
                }
                Self::stroke_line(pixels, size, from, to, 0, color);
                from = to;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circles_reach_the_surface_at_different_times() {
        assert!(surface_radius(P_SPEED, 7.0, 50.0).is_none());
        assert!(surface_radius(P_SPEED, 10.0, 50.0).is_some());
        assert!(surface_radius(S_SPEED, 10.0, 50.0).is_none());
        let mut raster = Raster::default();
        raster.resize(450, 450);
        let center = Location {
            lon: 142.0,
            lat: 38.0,
        };
        let (x, y) = project(center);
        let wavefront = Wavefront::demo(45, 18.0);
        let extent = Extent {
            west: x - 2.0,
            north: y + 2.0,
            step: 0.01,
        };
        raster.draw_wavefront(center, wavefront, extent, Map::Text);
        assert!(raster.pixels.contains(&P_WAVE));
        assert!(raster.pixels.contains(&S_WAVE));
        assert!(!raster.pixels.contains(&P_WAVE_OUTLINE));
        assert!(!raster.pixels.contains(&S_WAVE_OUTLINE));

        let mut braille = Raster::default();
        braille.resize(raster.width, raster.height);
        braille.pixels.fill(super::super::WARNING);
        braille.draw_wavefront(center, wavefront, extent, Map::Braille);
        assert!(
            braille
                .pixels
                .iter()
                .all(|&pixel| pixel == super::super::WARNING)
        );
        assert_eq!(braille.waves, raster.pixels);

        let wave_pixels = |raster: &Raster, color| {
            raster
                .pixels
                .iter()
                .filter(|&&pixel| pixel == color)
                .count()
        };
        let counts = [P_WAVE, S_WAVE].map(|color| wave_pixels(&raster, color));
        raster.pixels.fill(super::super::WARNING);
        raster.draw_wavefront(
            center,
            wavefront,
            extent,
            Map::Image(crate::graphics::Image::Sixel((15, 31))),
        );
        assert_eq!(
            [P_WAVE, S_WAVE].map(|color| wave_pixels(&raster, color)),
            counts
        );
        for (color, outline_color) in [(P_WAVE, P_WAVE_OUTLINE), (S_WAVE, S_WAVE_OUTLINE)] {
            let top = raster
                .pixels
                .iter()
                .position(|&pixel| pixel == color)
                .unwrap();
            assert_eq!(raster.pixels[top - raster.width], outline_color);
        }
    }
}
