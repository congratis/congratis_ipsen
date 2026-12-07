//! Создание готовых Outlook-приглашений без серверной рассылки.
use crate::models::InvitationLink;

/// Собирает ZIP с отдельным MIME-письмом для каждого персонального приглашения.
pub(crate) fn invitations_zip(links: &[InvitationLink], tree_url: &str) -> Vec<u8> {
    let mut local = Vec::new();
    let mut central = Vec::new();

    for link in links {
        let filename = format!("Шар-{:02}.eml", link.ornament_number);
        let message = invitation_email(link.ornament_number, &link.url, tree_url);
        append_zip_entry(
            &mut local,
            &mut central,
            filename.as_bytes(),
            message.as_bytes(),
        );
    }

    let central_offset = local.len() as u32;
    let central_size = central.len() as u32;
    let count = links.len().min(u16::MAX as usize) as u16;
    local.extend_from_slice(&central);
    push_u32(&mut local, 0x0605_4b50);
    push_u16(&mut local, 0);
    push_u16(&mut local, 0);
    push_u16(&mut local, count);
    push_u16(&mut local, count);
    push_u32(&mut local, central_size);
    push_u32(&mut local, central_offset);
    push_u16(&mut local, 0);
    local
}

fn invitation_email(number: i16, personal_url: &str, tree_url: &str) -> String {
    const BOUNDARY: &str = "congratis-invitation-alternative";
    let subject = base64("Приглашение на праздничную ёлку Congratis".as_bytes());
    let plain = format!(
        "Здравствуйте!\n\nПриглашаем вас присоединиться к Congratis — нашей праздничной ёлке поздравлений.\n\nПерсональная ссылка для вашего шара №{number}:\n{personal_url}\n\nОткрыть праздничную ёлку:\n{tree_url}\n\nБудем рады вашему участию!\n\nС наилучшими пожеланиями,\nКоманда Congratis\n"
    );
    let html = invitation_html(number, personal_url, tree_url);

    format!(
        "Subject: =?UTF-8?B?{subject}?=\r\nX-Unsent: 1\r\nMIME-Version: 1.0\r\nContent-Type: multipart/alternative; boundary=\"{BOUNDARY}\"\r\n\r\n--{BOUNDARY}\r\nContent-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n--{BOUNDARY}\r\nContent-Type: text/html; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n--{BOUNDARY}--\r\n",
        base64_lines(plain.as_bytes()),
        base64_lines(html.as_bytes()),
    )
}

fn invitation_html(number: i16, personal_url: &str, tree_url: &str) -> String {
    let personal_url = html_escape(personal_url);
    let tree_url = html_escape(tree_url);
    format!(
        r##"<!doctype html>
<html lang="ru">
<head><meta charset="UTF-8"><meta name="viewport" content="width=device-width, initial-scale=1.0"><title>Приглашение в Congratis</title></head>
<body style="margin:0;padding:24px 8px;background-color:#f3f0e8;font-family:Arial,Helvetica,sans-serif;color:#24342b;">
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="border-collapse:collapse;">
<tr><td align="center">
<table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" style="width:100%;max-width:600px;border-collapse:collapse;background-color:#ffffff;">
<tr><td style="padding:36px 32px 12px;text-align:center;">
<p style="margin:0 0 12px;color:#a13b35;font-size:12px;letter-spacing:2px;font-weight:bold;">CONGRATIS</p>
<h1 style="margin:0;color:#244b36;font-family:Georgia,serif;font-size:30px;line-height:1.2;font-weight:normal;">Приглашаем на праздничную ёлку!</h1>
</td></tr>
<tr><td style="padding:16px 32px 28px;font-size:16px;line-height:1.6;">
<p style="margin:0 0 16px;">Здравствуйте!</p>
<p style="margin:0 0 18px;">Приглашаем вас присоединиться к Congratis — нашей ёлке добрых пожеланий. Оставьте своё поздравление и станьте частью общего праздника.</p>
<p style="margin:0 0 10px;font-weight:bold;">Ваша персональная ссылка для шара №{number}:</p>
<p style="margin:0 0 18px;word-break:break-all;"><a href="{personal_url}" style="color:#244b36;">{personal_url}</a></p>
<table role="presentation" cellpadding="0" cellspacing="0" border="0" style="border-collapse:collapse;margin:0 auto 24px;">
<tr><td align="center" bgcolor="#244b36" style="background-color:#244b36;padding:13px 24px;">
<a href="{personal_url}" style="display:inline-block;color:#ffffff;text-decoration:none;font-size:16px;font-weight:bold;">Перейти к своему шару</a>
</td></tr></table>
<p style="margin:0 0 12px;text-align:center;">А посмотреть на общую праздничную ёлку можно здесь:</p>
<table role="presentation" cellpadding="0" cellspacing="0" border="0" style="border-collapse:collapse;margin:0 auto 18px;">
<tr><td align="center" bgcolor="#a13b35" style="background-color:#a13b35;padding:13px 24px;">
<a href="{tree_url}" style="display:inline-block;color:#ffffff;text-decoration:none;font-size:16px;font-weight:bold;">Открыть праздничную ёлку</a>
</td></tr></table>
<p style="margin:0 0 8px;font-size:13px;color:#68756c;">Если кнопка не отображается, откройте ссылку: <a href="{tree_url}" style="color:#244b36;">{tree_url}</a></p>
<p style="margin:22px 0 0;">Будем рады вашему участию!</p>
<p style="margin:12px 0 0;">С наилучшими пожеланиями,<br>Команда Congratis</p>
</td></tr>
<tr><td style="padding:16px 32px;background-color:#f3f0e8;text-align:center;color:#68756c;font-size:12px;">Это персональное приглашение. Не пересылайте свою ссылку другим участникам.</td></tr>
</table>
</td></tr></table>
</body></html>"##
    )
}

fn html_escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

fn base64_lines(bytes: &[u8]) -> String {
    let encoded = base64(bytes);
    encoded
        .as_bytes()
        .chunks(76)
        .map(|line| std::str::from_utf8(line).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\r\n")
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = *chunk.get(1).unwrap_or(&0);
        let third = *chunk.get(2).unwrap_or(&0);
        encoded.push(TABLE[(first >> 2) as usize] as char);
        encoded.push(TABLE[(((first & 0x03) << 4) | (second >> 4)) as usize] as char);
        encoded.push(if chunk.len() > 1 {
            TABLE[(((second & 0x0f) << 2) | (third >> 6)) as usize] as char
        } else {
            '='
        });
        encoded.push(if chunk.len() > 2 {
            TABLE[(third & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    encoded
}

fn append_zip_entry(local: &mut Vec<u8>, central: &mut Vec<u8>, filename: &[u8], content: &[u8]) {
    let offset = local.len() as u32;
    let size = content.len() as u32;
    let checksum = crc32(content);
    let name_len = filename.len() as u16;
    const UTF8: u16 = 0x0800;

    push_u32(local, 0x0403_4b50);
    push_u16(local, 20);
    push_u16(local, UTF8);
    push_u16(local, 0);
    push_u16(local, 0);
    push_u16(local, 0);
    push_u32(local, checksum);
    push_u32(local, size);
    push_u32(local, size);
    push_u16(local, name_len);
    push_u16(local, 0);
    local.extend_from_slice(filename);
    local.extend_from_slice(content);

    push_u32(central, 0x0201_4b50);
    push_u16(central, 20);
    push_u16(central, 20);
    push_u16(central, UTF8);
    push_u16(central, 0);
    push_u16(central, 0);
    push_u16(central, 0);
    push_u32(central, checksum);
    push_u32(central, size);
    push_u32(central, size);
    push_u16(central, name_len);
    push_u16(central, 0);
    push_u16(central, 0);
    push_u16(central, 0);
    push_u32(central, 0);
    push_u32(central, offset);
    central.extend_from_slice(filename);
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0_u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (0_u32.wrapping_sub(crc & 1)));
        }
    }
    !crc
}

fn push_u16(output: &mut Vec<u8>, value: u16) {
    output.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(output: &mut Vec<u8>, value: u32) {
    output.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::{base64, html_escape, invitation_email, invitation_html, invitations_zip};
    use crate::models::InvitationLink;

    #[test]
    fn base64_encodes_padding_and_utf8_bytes() {
        assert_eq!(base64(b"Hello"), "SGVsbG8=");
        assert_eq!(base64("ёлка".as_bytes()), "0ZHQu9C60LA=");
    }

    #[test]
    fn html_escapes_attribute_delimiters() {
        assert_eq!(
            html_escape("https://x.test/?a=1&b=\"<x>"),
            "https://x.test/?a=1&amp;b=&quot;&lt;x&gt;"
        );
    }

    #[test]
    fn email_contains_personal_and_public_tree_links() {
        let personal_url = "https://congratis.online/#invite=secret";
        let tree_url = "https://congratis.online/";
        let html = invitation_html(7, personal_url, tree_url);
        let email = invitation_email(7, personal_url, tree_url);
        assert!(html.contains(&format!("href=\"{personal_url}\"")));
        assert!(html.contains(&format!("href=\"{tree_url}\"")));
        assert!(html.contains("Открыть праздничную ёлку"));
        assert!(email.contains("multipart/alternative"));
        assert!(email.contains("X-Unsent: 1"));
        assert!(!email.contains("To:"));
    }

    #[test]
    fn zip_contains_utf8_slot_filenames_and_valid_signatures() {
        let links = vec![
            InvitationLink {
                ornament_number: 1,
                url: "https://congratis.online/#invite=one".into(),
            },
            InvitationLink {
                ornament_number: 12,
                url: "https://congratis.online/#invite=twelve".into(),
            },
        ];
        let archive = invitations_zip(&links, "https://congratis.online/");
        assert!(archive.starts_with(b"PK\x03\x04"));
        assert!(archive\n            .windows(4)\n            .any(|window| window == &[0x50, 0x4b, 0x05, 0x06]));
        let names = String::from_utf8_lossy(&archive);
        assert!(names.contains("Шар-01.eml"));
        assert!(names.contains("Шар-12.eml"));
    }
}
