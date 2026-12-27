use sector42_bsp::{load, load_map, load_with_palette, maps, palette};

fn write(dst: &mut [u8], at: usize, n: i32) {
    dst[at..at + 4].copy_from_slice(&n.to_le_bytes());
}

// A single textured floor, stored clockwise with a reversed edge and plane.
fn map() -> Vec<u8> {
    let mut lumps: [Vec<u8>; 15] = Default::default();
    lumps[0] = br#"
        { "classname" "worldspawn" "message" "Test pad" }
        // Single-player spawn should take precedence.
        { "classname" "info_player_deathmatch" "origin" "0 0 0" }
        { "angle" "90" "origin" "128 128 24" "classname" "info_player_start" }
        { "classname" "monster_drone" "origin" "100 120 40" }
        { "classname" "item_core" "origin" "80 40 20" }
        { "classname" "light" "origin" "80 120 16" }
    "#
    .to_vec();
    lumps[0].push(0);
    lumps[1] = vec![0; 20];
    write(&mut lumps[1], 8, (-1f32).to_bits() as i32);
    let tex = &mut lumps[2];
    tex.resize(48, 0);
    write(tex, 0, 1);
    write(tex, 4, 8);
    tex[8..11].copy_from_slice(b"pad");
    write(tex, 24, 16);
    write(tex, 28, 16);
    write(tex, 32, 40);
    tex.extend(0..=255);

    for p in [
        [0f32, 0., 0.],
        [0., 256., 0.],
        [256., 256., 0.],
        [256., 0., 0.],
    ] {
        lumps[3].extend(p.into_iter().flat_map(f32::to_le_bytes));
    }
    lumps[6] = [1f32, 0., 0., 8., 0., 1., 0., 0., 0., 0.]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
    lumps[7] = vec![0; 20];
    lumps[7][2] = 1;
    lumps[7][8] = 4;
    lumps[12] = [0u16, 0, 0, 1, 2, 1, 2, 3, 3, 0]
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect();
    lumps[13] = [1i32, -2, 3, 4]
        .into_iter()
        .flat_map(i32::to_le_bytes)
        .collect();
    lumps[14] = vec![0; 64];
    write(&mut lumps[14], 60, 1);

    let mut bsp = vec![0; 124];
    write(&mut bsp, 0, 29);
    for (i, lump) in lumps.into_iter().enumerate() {
        let start = bsp.len() as i32;
        write(&mut bsp, 4 + 8 * i, start);
        write(&mut bsp, 8 + 8 * i, lump.len() as i32);
        bsp.extend(lump);
    }
    bsp
}

fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut pak = vec![0; 12 + files.len() * 64];
    pak[..4].copy_from_slice(b"PACK");
    write(&mut pak, 4, 12);
    write(&mut pak, 8, (files.len() * 64) as i32);
    for (i, (path, data)) in files.iter().enumerate() {
        let start = pak.len() as i32;
        let offset = 12 + i * 64;
        pak[offset..offset + path.len()].copy_from_slice(path.as_bytes());
        write(&mut pak, offset + 56, start);
        write(&mut pak, offset + 60, data.len() as i32);
        pak.extend_from_slice(data);
    }
    pak
}

#[test]
fn imports_spawn_uvs_and_corrects_winding() {
    let level = load(&map()).unwrap();
    assert_eq!(level.name, "Test pad");
    assert_eq!(level.spawn, [128., 128., 24.]);
    assert_eq!(level.yaw, 90.);
    assert!(level.hulls.is_none());
    assert_eq!(
        level.markers,
        [
            [0., 0., 0.],
            level.spawn,
            [100., 120., 40.],
            [80., 40., 20.]
        ]
    );
    let v = level.vertices;
    assert_eq!(v.len(), 6);
    assert_eq!(v[0].normal, [0., 0., 1.]);
    assert_eq!(v[0].uv, [0.5, 0.]);
    assert_eq!(v[1].uv, [16.5, 16.]);
    assert_eq!(v[2].uv, [0.5, 16.]);
    assert_eq!(v[4].position, [256., 0., 0.]);
    assert_eq!(level.textures[0].name, "pad");
    assert_eq!(&level.textures[0].rgba[4..8], &[1, 1, 1, 255]);
}

#[test]
fn archive_prefers_start_and_decodes_palette() {
    let mut palette = [0; 768];
    palette[3..6].copy_from_slice(&[42, 17, 99]);
    let mut other = map();
    let title = other.windows(8).position(|w| w == b"Test pad").unwrap();
    other[title..title + 8].copy_from_slice(b"Room two");
    let data = archive(&[
        ("maps/other.bsp", &other),
        ("Maps/Start.BSP", &map()),
        ("gfx/palette.lmp", &palette),
    ]);
    assert_eq!(maps(&data).unwrap(), ["start", "other"]);
    let other = load_with_palette(&data, "other", &[0; 768]).unwrap();
    assert_eq!(other.name, "Room two");
    assert_eq!(&other.textures[0].rgba[4..8], &[42, 17, 99, 255]);
    assert!(load_map(&data, "not-present").is_err());
    let level = load(&data).unwrap();
    assert_eq!(level.name, "Test pad");
    assert_eq!(&level.textures[0].rgba[4..8], &[42, 17, 99, 255]);
}

#[test]
fn rejects_partial_and_malformed_data() {
    let data = archive(&[("maps/pad.bsp", &map())]);
    for end in 0..data.len() {
        assert!(load(&data[..end]).is_err());
    }
    let mut bsp = map();
    for end in 0..bsp.len() {
        assert!(load(&bsp[..end]).is_err());
    }
    let surfedges = bsp.len() - 64 - 16;
    write(&mut bsp, surfedges, i32::MIN);
    assert!(load(&bsp).unwrap_err().contains("edge index"));
    write(&mut bsp, 4, i32::MAX);
    assert!(load(&bsp).is_err());
}

#[test]
fn archive_skips_bsp_models_without_player_starts() {
    let mut item = map();
    write(&mut item, 8, 0);
    let data = archive(&[("maps/model.bsp", &item), ("maps/pad.bsp", &map())]);
    assert_eq!(load(&data).unwrap().name, "Test pad");
    assert_eq!(maps(&data).unwrap(), ["pad"]);
}

#[test]
fn invalid_texture_sizes_are_rejected_before_allocation() {
    let mut bsp = map();
    let textures = i32::from_le_bytes(bsp[20..24].try_into().unwrap()) as usize;
    write(&mut bsp, textures + 24, i32::MAX);
    assert!(load(&bsp).unwrap_err().contains("dimensions"));
}

#[test]
fn uses_companion_archive_palette_for_a_standalone_bsp() {
    let source = archive(&[("gfx/palette.lmp", &[42; 768])]);
    let bsp = map();
    assert_eq!(maps(&bsp).unwrap(), ["bsp29"]);
    let level = load_with_palette(&bsp, "bsp29", palette(&source).unwrap()).unwrap();
    assert_eq!(&level.textures[0].rgba[4..8], &[42, 42, 42, 255]);
    let gray = load_with_palette(&bsp, "bsp29", &[9; 100]).unwrap();
    assert_eq!(&gray.textures[0].rgba[4..8], &[1, 1, 1, 255]);
}

fn lump(bsp: &mut Vec<u8>, id: usize, data: &[u8]) {
    let offset = bsp.len() as i32;
    write(bsp, 4 + 8 * id, offset);
    write(bsp, 8 + 8 * id, data.len() as i32);
    bsp.extend_from_slice(data);
}

fn with_hulls() -> Vec<u8> {
    let mut bsp = map();
    // Floor at Z=0, player origin at least 24 units up, wall at X=200.
    let mut planes = vec![0; 60];
    write(&mut planes, 8, (-1f32).to_bits() as i32);
    write(&mut planes, 28, 1f32.to_bits() as i32);
    write(&mut planes, 32, 24f32.to_bits() as i32);
    write(&mut planes, 40, 1f32.to_bits() as i32);
    write(&mut planes, 52, 200f32.to_bits() as i32);
    lump(&mut bsp, 1, &planes);
    let mut nodes = [0; 24];
    nodes[4..6].copy_from_slice(&(-1i16).to_le_bytes());
    nodes[6..8].copy_from_slice(&(-2i16).to_le_bytes());
    lump(&mut bsp, 5, &nodes);
    let mut leaves = [0; 56];
    write(&mut leaves, 0, -2);
    write(&mut leaves, 28, -3);
    lump(&mut bsp, 10, &leaves);
    let clips: Vec<_> = [1i16, 0, 1, -2, 2, 0, -2, -1]
        .into_iter()
        .flat_map(i16::to_le_bytes)
        .collect();
    lump(&mut bsp, 9, &clips);
    bsp
}

#[test]
fn distinguishes_ray_and_player_hulls_and_handles_solid_starts() {
    let hulls = load(&with_hulls()).unwrap().hulls.unwrap();
    let top = [0., 0., 48.];
    assert_eq!(hulls.contents(false, top), -3);
    assert_eq!(hulls.contents(true, top), -1);
    let ray = hulls.trace(false, top, [0., 0., -48.]);
    assert_eq!(ray.normal, [0., 0., 1.]);
    assert!((ray.fraction * 96. - 47.96875).abs() < 0.0001);
    let player = hulls.trace(true, top, [0.; 3]);
    assert!(!player.start_solid);
    assert!((player.fraction * 48. - 23.96875).abs() < 0.0001);
    assert!(hulls.trace(true, [0.; 3], top).start_solid);
    assert_eq!(hulls.trace(true, top, [0., 0., 24.]).fraction, 1.);
    let wall = hulls.trace(true, top, [500., 0., 0.]);
    assert_eq!(wall.normal, [-1., 0., 0.]);
    assert!((wall.fraction * 500. - 199.96875).abs() < 0.0001);
    assert_eq!(hulls.contents(false, [f32::NAN; 3]), -2);
}

#[test]
fn rejects_cycles_and_invalid_children_before_traversal() {
    for index in [0i16, 2000, -5000] {
        let mut bsp = with_hulls();
        let child = bsp.len() - 12;
        bsp[child..child + 2].copy_from_slice(&index.to_le_bytes());
        assert!(load(&bsp).is_err());
    }
}

#[test]
fn bsp2_uses_extended_record_sizes_and_indices() {
    let mut bsp = with_hulls();
    bsp[..4].copy_from_slice(b"BSP2");
    let mut face = [0; 28];
    write(&mut face, 4, 1);
    write(&mut face, 12, 4);
    face[20..24].copy_from_slice(&[0, 255, 255, 255]);
    write(&mut face, 24, 2);
    lump(&mut bsp, 7, &face);
    let mut lighting = vec![63; 2 + 18 * 17];
    lighting[2] = 92;
    lump(&mut bsp, 8, &lighting);
    let edges: Vec<_> = [0i32, 0, 0, 1, 2, 1, 2, 3, 3, 0]
        .into_iter()
        .flat_map(i32::to_le_bytes)
        .collect();
    lump(&mut bsp, 12, &edges);

    let mut nodes = [0; 44];
    write(&mut nodes, 4, -1);
    write(&mut nodes, 8, -2);
    lump(&mut bsp, 5, &nodes);
    let mut leaves = [0; 88];
    write(&mut leaves, 0, -2);
    write(&mut leaves, 44, -3);
    lump(&mut bsp, 10, &leaves);

    // Reach a clipnode beyond 16-bit index space.
    let mut clips = vec![0; 65537 * 12];
    write(&mut clips, 0, 1);
    write(&mut clips, 4, 65536);
    write(&mut clips, 8, -2);
    let wall = 65536 * 12;
    write(&mut clips, wall, 2);
    write(&mut clips, wall + 4, -2);
    write(&mut clips, wall + 8, -1);
    lump(&mut bsp, 9, &clips);

    assert_eq!(maps(&bsp).unwrap(), ["bsp2"]);
    let level = load_map(&bsp, "bsp2").unwrap();
    assert_eq!(level.vertices.len(), 6);
    assert_eq!(level.lightmap[2048], 92);
    assert_eq!(level.vertices[0].light_uv, [1., 1.5]);
    let hulls = level.hulls.unwrap();
    assert_eq!(hulls.contents(false, level.spawn), -3);
    assert_eq!(
        hulls.trace(true, level.spawn, [210., 128., 24.]).normal,
        [-1., 0., 0.]
    );
}

#[test]
fn atlas_selects_steady_style_and_addresses_sample_centers() {
    let mut bsp = map();
    let face = i32::from_le_bytes(bsp[60..64].try_into().unwrap()) as usize;
    bsp[face + 12..face + 16].copy_from_slice(&[3, 0, 255, 255]);
    // The test floor spans U=.5..16.5 and V=0..16 on the sample grid.
    let mut data = vec![255; 18 * 17];
    data.extend((0..17).flat_map(|y| (0..18).map(move |x| 10 * y + x)));
    lump(&mut bsp, 8, &data);
    let level = load(&bsp).unwrap();
    assert_eq!(level.lightmap.len(), 2048 * 18);
    assert_eq!(level.lightmap[0], 128);
    assert_eq!(level.lightmap[2048], 0);
    assert_eq!(level.lightmap[2048 * 17 + 17], 177);
    assert_eq!(level.vertices[0].light_uv, [1., 1.5]);
    assert_eq!(level.vertices[1].light_uv, [17., 17.5]);
}

#[test]
fn malformed_lighting_defaults_to_neutral_without_losing_geometry() {
    let mut bsp = map();
    lump(&mut bsp, 8, &[20; 3]);
    for offset in [None, Some(i32::MAX)] {
        if let Some(value) = offset {
            write(&mut bsp, 4 + 8 * 8, value);
        }
        let level = load(&bsp).unwrap();
        assert_eq!(level.lightmap, vec![128; 2048]);
        assert_eq!(level.vertices.len(), 6);
        assert!(level.vertices.iter().all(|v| v.light_uv == [0.5; 2]));
    }
}
