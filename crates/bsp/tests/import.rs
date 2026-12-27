use sector42_bsp::load;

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
}

#[test]
fn invalid_texture_sizes_are_rejected_before_allocation() {
    let mut bsp = map();
    let textures = i32::from_le_bytes(bsp[20..24].try_into().unwrap()) as usize;
    write(&mut bsp, textures + 24, i32::MAX);
    assert!(load(&bsp).unwrap_err().contains("dimensions"));
}
