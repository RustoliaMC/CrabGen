//! Simple pieces, igloo stacks and shipwreck templates.

use super::{Bounds, Compound, Error, Layout, RandomSource, Tag, Transform};

impl Layout<'_> {
    pub(super) fn treasure(&mut self) {
        let [x, y, z] = self.origin;
        let point = [x + 9, y, z + 9];
        self.add(
            "btp",
            -1,
            Bounds {
                min: point,
                max: point,
            },
            Compound::new(),
        );
    }

    pub(super) fn monument(&mut self) -> Result<(), Error> {
        // Only the outer building is serialized. Vanilla rebuilds the rooms
        // from the same stream when it reloads the start for placement.
        let [x, _, z] = self.origin;
        let orientation = (self.random.next_int_bound(4)? + 2) % 4;
        let bounds = Bounds {
            min: [x - 29, 39, z - 29],
            max: [x + 28, 61, z + 28],
        };
        self.add("omb", orientation, bounds, Compound::new());
        Ok(())
    }

    pub(super) fn hut(&mut self) -> Result<(), Error> {
        self.scattered("tesh", [7, 7, 9], &["Witch", "Cat"])
    }

    pub(super) fn jungle(&mut self) -> Result<(), Error> {
        self.scattered(
            "tejp",
            [12, 10, 15],
            &[
                "placedMainChest",
                "placedHiddenChest",
                "placedTrap1",
                "placedTrap2",
            ],
        )
    }

    pub(super) fn desert(&mut self) -> Result<(), Error> {
        self.scattered(
            "tedp",
            [21, 15, 21],
            &[
                "hasPlacedChest0",
                "hasPlacedChest1",
                "hasPlacedChest2",
                "hasPlacedChest3",
            ],
        )
    }

    fn scattered(
        &mut self,
        piece: &str,
        [width, height, depth]: [i32; 3],
        flags: &[&str],
    ) -> Result<(), Error> {
        // Horizontal draws start at north. The saved direction index starts
        // at south. The stored dimensions stay local even for an east-west box.
        let orientation = (self.random.next_int_bound(4)? + 2) % 4;
        let [dx, dz] = if orientation % 2 == 0 {
            [width, depth]
        } else {
            [depth, width]
        };
        let [x, _, z] = self.origin;
        let bounds = Bounds {
            min: [x, 64, z],
            max: [x + dx - 1, 63 + height, z + dz - 1],
        };
        let mut fields = Compound::from([
            ("Width".into(), Tag::Int(width)),
            ("Height".into(), Tag::Int(height)),
            ("Depth".into(), Tag::Int(depth)),
            ("HPos".into(), Tag::Int(-1)),
        ]);
        fields.extend(flags.iter().map(|&name| (name.into(), Tag::Byte(0))));
        self.add(piece, orientation, bounds, fields);
        Ok(())
    }

    pub(super) fn igloo(&mut self) -> Result<(), Error> {
        let rotation = self.rotation()?;
        let [x, y, z] = self.origin;
        let append = |layout: &mut Self, id: &str, origin, pivot| {
            layout.template(
                "iglu",
                id,
                Transform {
                    origin,
                    pivot,
                    rotation,
                    ..Transform::default()
                },
                Compound::new(),
            )
        };
        if self.random.next_double() < 0.5 {
            let depth = self.random.next_int_bound(8)? + 4;
            append(
                self,
                "igloo/bottom",
                [x, y - 3 - depth * 3, z - 2],
                [3, 6, 7],
            )?;
            for i in 0..depth - 1 {
                append(
                    self,
                    "igloo/middle",
                    [x + 2, y - 3 - i * 3, z + 4],
                    [1, 3, 1],
                )?;
            }
        }
        append(self, "igloo/top", [x, y, z], [3, 5, 5])
    }

    pub(super) fn ship(&mut self, beached: bool) -> Result<(), Error> {
        let rotation = self.rotation()?;
        let roll = self.random.next_int_bound(if beached { 11 } else { 20 })?;
        let id = ship_name(roll, beached);
        let transform = Transform {
            origin: self.origin,
            pivot: [4, 0, 15],
            rotation,
            ..Transform::default()
        };
        let fields = Compound::from([
            ("isBeached".into(), Tag::Byte(i8::from(beached))),
            ("height_adjusted".into(), Tag::Byte(0)),
        ]);
        self.template("shipwreck", &id, transform, fields)
    }
}

// Index the complete ocean pool as two groups of ten, intact then
// degraded. The beached pool omits inverted ships and degraded sideways
// ships. Preserve the relative positions in the original draw.
fn ship_name(index: i32, beached: bool) -> String {
    let index = match (beached, index) {
        (true, 1..=7) => index + 3,
        (true, 8..) => index + 9,
        _ => index,
    };
    let variant = index % 10;
    let mut name = if variant == 0 {
        "shipwreck/with_mast".to_owned()
    } else {
        let hull = match variant {
            1..=3 => "upsidedown",
            4..=6 => "sideways",
            _ => "rightsideup",
        };
        let length = match variant % 3 {
            1 => "full",
            2 => "fronthalf",
            _ => "backhalf",
        };
        format!("shipwreck/{hull}_{length}")
    };
    if index >= 10 {
        name.push_str("_degraded");
    }
    name
}
