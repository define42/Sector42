//! Parse only the world title and player starts. Entities and scripts never run.

fn token<'a>(input: &mut &'a str) -> Result<&'a str, String> {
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

pub(super) fn read(bytes: &[u8], mut name: String) -> Result<(String, [f32; 3], f32), String> {
    if bytes.len() > 4 * 1024 * 1024 {
        return Err("Entity list too large".into());
    }
    let text = String::from_utf8_lossy(bytes);
    let mut input = text.trim_end_matches('\0');
    let mut player = None;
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
        if class == "info_player_start"
            || (player.is_none() && matches!(class, "info_player_deathmatch" | "info_player_coop"))
        {
            player = Some((origin, yaw));
            if class == "info_player_start" {
                break;
            }
        }
    }
    let (origin, yaw) = player.ok_or("No player start in this map")?;
    let mut coords = origin.split_whitespace();
    let mut coord = || number(coords.next().unwrap_or(""));
    Ok((name, [coord()?, coord()?, coord()?], number(yaw)?))
}
