//! Extract the world title, player start and point markers. Entities and scripts never run.

pub(super) fn token<'a>(input: &mut &'a str) -> Result<&'a str, String> {
    loop {
        *input = input.trim_start();
        if input.starts_with("//") {
            *input = input.split_once('\n').map_or("", |(_, tail)| tail);
        } else {
            break;
        }
    }
    if let Some(rest) = input.strip_prefix('"') {
        let (value, tail) = rest.split_once('"').ok_or("Unterminated entity string")?;
        *input = tail;
        return Ok(value);
    }
    let len = if input.starts_with(['{', '}']) {
        1
    } else {
        input
            .find(['{', '}', ' ', '\t', '\r', '\n'])
            .unwrap_or(input.len())
    };
    let (value, tail) = input.split_at(len);
    *input = tail;
    Ok(value)
}

fn number(text: &str) -> Result<f32, String> {
    text.parse::<f32>()
        .ok()
        .filter(|v| v.abs() < 1e7)
        .ok_or_else(|| "Invalid player start".to_string())
}

pub(super) fn position(origin: &str) -> Result<[f32; 3], String> {
    let mut coords = origin.split_whitespace();
    let mut coord = || number(coords.next().unwrap_or(""));
    Ok([coord()?, coord()?, coord()?])
}

pub(super) struct Metadata {
    pub name: String,
    pub spawn: [f32; 3],
    pub yaw: f32,
    pub markers: Vec<[f32; 3]>,
}

pub(super) fn read(bytes: &[u8], mut name: String) -> Result<Metadata, String> {
    if bytes.len() > 4 * 1024 * 1024 {
        return Err("Entity list too large".into());
    }
    let text = String::from_utf8_lossy(bytes);
    let mut input = text.trim_end_matches('\0');
    let mut markers = Vec::new();
    let mut player = None;
    let mut primary = false;
    loop {
        match token(&mut input)? {
            "" => break,
            "{" => {}
            _ => return Err("Expected entity opening brace".into()),
        }
        let (mut class, mut title, mut origin, mut yaw) = ("", "", "", "0");
        loop {
            let key = token(&mut input)?;
            match key {
                "}" => break,
                "" => return Err("Expected entity closing brace".into()),
                _ => {}
            }
            let value = token(&mut input)?;
            match key {
                "classname" => class = value,
                "message" => title = value,
                "origin" => origin = value,
                "angle" => yaw = value,
                "angles" => yaw = value.split_whitespace().nth(1).unwrap_or("0"),
                _ => {}
            }
        }
        if class == "worldspawn" && !title.trim().is_empty() {
            name = title.trim().chars().take(80).collect();
        }
        let start = class == "info_player_start";
        let alternate = matches!(class, "info_player_deathmatch" | "info_player_coop");
        if (!primary && start) || (player.is_none() && alternate) {
            player = Some((origin, yaw));
            primary = start;
        }
        if markers.len() < 4096
            && (start
                || alternate
                || class.starts_with("monster_")
                || class.starts_with("item_")
                || class.starts_with("weapon_"))
            && let Ok(pos) = position(origin)
        {
            markers.push(pos);
        }
    }
    let (origin, yaw) = player.ok_or("No player start in this map")?;
    Ok(Metadata {
        name,
        spawn: position(origin)?,
        yaw: number(yaw.trim())?,
        markers,
    })
}
