//! Создание готовых Outlook-приглашений без серверной рассылки.
use crate::models::InvitationLink;

/// Собирает ZIP с отдельным MIME-письмом для каждого персонального приглашения.
pub(crate) fn invitations_zip(campaign_name: &str, links: &[InvitationLink]) -> Vec<u8> {
    invitations_zip_at(campaign_name, links, dos_timestamp())
}

/// То же, что [`invitations_zip`], но с явным DOS-временем `(time, date)`.
/// Нужно тестам: в них время должно быть ненулевым, иначе ошибки в порядке
/// полей заголовка (например, `method` ↔ `time`) остаются незаметными.
fn invitations_zip_at(
    campaign_name: &str,
    links: &[InvitationLink],
    timestamp: (u16, u16),
) -> Vec<u8> {
    let mut local = Vec::new();
    let mut central = Vec::new();

    for link in links {
        let filename = format!("Шар-{:02}.eml", link.ornament_number);
        let message = invitation_email(campaign_name, link.ornament_number, &link.url);
        append_zip_entry(
            &mut local,
            &mut central,
            filename.as_bytes(),
            message.as_bytes(),
            timestamp,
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

fn invitation_email(campaign_name: &str, number: i16, personal_url: &str) -> String {
    const RELATED_BOUNDARY: &str = "campaign-invitation-related";
    const ALTERNATIVE_BOUNDARY: &str = "campaign-invitation-alternative";
    const BACKGROUND: &[u8] = include_bytes!("../../../../frontend/email_banner.jpg");
    let subject = encoded_subject(&format!("Приглашение: {campaign_name}"));
    let plain = format!(
        "Здравствуйте!\n\nПриглашаем вас принять участие в Новогодней елке добрых пожеланий.\n\nВаш персональный шар №{number} уже ждёт вас.\n\nКак принять участие:\n1. Нажмите кнопку «Открыть елку» и перейдите по персональной ссылке.\n2. Укажите фамилию и имя. Фотографию можно добавить по желанию.\n3. Напишите поздравление и нажмите «Опубликовать поздравление» — оно появится на общей ёлке.\n4. Когда откроется этап голосования, прочитайте поздравления команды и поставьте лайки тем, которые вам понравились. Количество лайков ограничено.\n5. После завершения голосования откроется праздничная презентация и будут объявлены три победителя.\n\nОткрыть елку:\n{personal_url}\n\nБудем рады вашему участию!\n\nС наилучшими пожеланиями,\n{campaign_name}\n\nЭто персональное приглашение. Не пересылайте свою ссылку другим участникам.\n"
    );
    let html = invitation_html(campaign_name, number, personal_url);

    format!(
        "Subject: {subject}\r\nX-Unsent: 1\r\nMIME-Version: 1.0\r\nContent-Type: multipart/related; type=\"multipart/alternative\"; boundary=\"{RELATED_BOUNDARY}\"\r\n\r\n--{RELATED_BOUNDARY}\r\nContent-Type: multipart/alternative; boundary=\"{ALTERNATIVE_BOUNDARY}\"\r\n\r\n--{ALTERNATIVE_BOUNDARY}\r\nContent-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n--{ALTERNATIVE_BOUNDARY}\r\nContent-Type: text/html; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n--{ALTERNATIVE_BOUNDARY}--\r\n--{RELATED_BOUNDARY}\r\nContent-Type: image/jpeg; name=\"email_banner.jpg\"\r\nContent-Transfer-Encoding: base64\r\nContent-ID: <email-banner>\r\nContent-Disposition: inline; filename=\"email_banner.jpg\"\r\n\r\n{}\r\n--{RELATED_BOUNDARY}--\r\n",
        base64_lines(plain.as_bytes()),
        base64_lines(html.as_bytes()),
        base64_lines(BACKGROUND),
    )
}

fn invitation_html(campaign_name: &str, number: i16, personal_url: &str) -> String {
    let campaign_name = html_escape(campaign_name);
    let personal_url = html_escape(personal_url);
    format!(
        r##"<!doctype html>
<html lang="ru" xmlns:o="urn:schemas-microsoft-com:office:office">
<head><meta charset="UTF-8"><meta name="viewport" content="width=device-width, initial-scale=1.0"><meta name="color-scheme" content="light"><meta name="supported-color-schemes" content="light"><title>Приглашение: {campaign_name}</title>
<!--[if gte mso 9]><xml><o:OfficeDocumentSettings><o:PixelsPerInch>96</o:PixelsPerInch></o:OfficeDocumentSettings></xml><![endif]-->
</head>
<body bgcolor="#0b2a24" style="margin:0;padding:28px 10px;background-color:#0b2a24;font-family:Arial,Helvetica,sans-serif;color:#edf5f0;">
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" bgcolor="#0b2a24" style="border-collapse:collapse;background-color:#0b2a24;">
<tr><td align="center" bgcolor="#0b2a24" style="padding:12px 0;background-color:#0b2a24;">
<!--[if mso]><table role="presentation" align="center" width="600" cellpadding="0" cellspacing="0" border="0"><tr><td><![endif]-->
<table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" bgcolor="#123b32" style="width:100%;max-width:600px;border-collapse:separate;border-spacing:0;background-color:#123b32;border:1px solid #31584e;">
<tr><td align="center" bgcolor="#123b32" style="padding:10px 12px 8px;background-color:#123b32;color:#789f91;font-family:Arial,Helvetica,sans-serif;font-size:13px;line-height:18px;letter-spacing:7px;">❄　✧　❅　✧　❄　✧　❅　✧　❄</td></tr>
<tr><td style="padding:0;font-size:0;line-height:0;background-color:#123b32;"><img src="cid:email-banner" width="598" height="399" alt="Иллюстрация к кампании {campaign_name}" style="display:block;width:100%;max-width:598px;height:auto;border:0;outline:none;text-decoration:none;color:#edf5f0;font-family:Arial,Helvetica,sans-serif;font-size:14px;line-height:20px;"></td></tr>
<tr><td align="center" bgcolor="#123b32" style="padding:28px 32px 18px;background-color:#123b32;">
<p style="margin:0 0 14px;color:#b3c9bf;font-family:Arial,Helvetica,sans-serif;font-size:12px;letter-spacing:3px;font-weight:bold;">ПЕРСОНАЛЬНОЕ ПРИГЛАШЕНИЕ</p>
<h1 style="margin:0;color:#edf5f0;font-family:Georgia,'Times New Roman',serif;font-size:30px;line-height:1.2;font-weight:normal;">{campaign_name}</h1>
<table role="presentation" width="72" cellpadding="0" cellspacing="0" border="0" bgcolor="#123b32" style="border-collapse:collapse;margin:22px auto 0;background-color:#123b32;"><tr><td height="2" bgcolor="#d9b96e" style="height:2px;background-color:#d9b96e;font-size:0;line-height:0;">&nbsp;</td></tr></table>
</td></tr>
<tr><td bgcolor="#123b32" style="padding:14px 38px 30px;background-color:#123b32;font-family:Arial,Helvetica,sans-serif;font-size:16px;line-height:26px;color:#edf5f0;">
<p style="margin:0 0 16px;">Здравствуйте!</p>
<p style="margin:0 0 18px;">Приглашаем вас принять участие в Новогодней елке добрых пожеланий. Ваш персональный шар №{number} уже ждёт вас.</p>
<h2 style="margin:24px 0 12px;color:#edf5f0;font-family:Arial,Helvetica,sans-serif;font-size:18px;line-height:1.3;">Как принять участие</h2>
<ol style="margin:0 0 24px;padding-left:22px;">
<li style="margin:0 0 10px;">Нажмите кнопку «Открыть елку» и перейдите по персональной ссылке.</li>
<li style="margin:0 0 10px;">Укажите фамилию и имя. Фотографию можно добавить по желанию.</li>
<li style="margin:0 0 10px;">Напишите поздравление и нажмите «Опубликовать поздравление» — оно появится на общей ёлке.</li>
<li style="margin:0 0 10px;">Когда откроется этап голосования, прочитайте поздравления команды и поставьте лайки тем, которые вам понравились. Количество лайков ограничено.</li>
<li style="margin:0 0 10px;">После завершения голосования откроется праздничная презентация и будут объявлены три победителя.</li>
</ol>
<table role="presentation" cellpadding="0" cellspacing="0" border="0" align="center" bgcolor="#d9b96e" style="border-collapse:separate;border-spacing:0;margin:0 auto 8px;background-color:#d9b96e;">
<tr><td align="center" bgcolor="#d9b96e" style="background-color:#d9b96e;border:1px solid #d9b96e;padding:15px 30px;">
<a href="{personal_url}" style="display:inline-block;color:#0b2a24;text-decoration:none;font-family:Arial,Helvetica,sans-serif;font-size:16px;line-height:1.3;font-weight:bold;">Открыть елку <!--[if !mso]><!--><svg xmlns="http://www.w3.org/2000/svg" width="18" height="20" viewBox="0 0 18 20" role="img" aria-label="Новогодняя елка" style="vertical-align:-4px;"><path d="M9 1 4 8h3l-4 5h4v4h4v-4h4l-3-5h3L9 1Z" fill="#0b2a24"/><path d="M9 1 4 8h3l-4 5h4v4h4v-4h4l-3-5h3L9 1Z" fill="none" stroke="#0b2a24" stroke-width=".7"/><path d="M9 5v2m-3 3h6m-7 3h8" stroke="#f5df9b" stroke-width="1"/></svg><!--<![endif]--><!--[if mso]><span style="font-size:18px;">🎄</span><![endif]--></a>
</td></tr></table>
<p style="margin:0;text-align:center;color:#b3c9bf;font-size:12px;line-height:18px;">Кнопка открывает вашу персональную ссылку. Сохраните это письмо, чтобы вернуться к кампании позже.</p>
<p style="margin:26px 0 0;">Будем рады вашему участию!</p>
<p style="margin:12px 0 0;">С наилучшими пожеланиями,<br><span style="color:#d9b96e;font-weight:bold;">{campaign_name}</span></p>
</td></tr>
<tr><td bgcolor="#102f28" style="padding:16px 30px;background-color:#102f28;border-top:1px solid #31584e;text-align:center;color:#b3c9bf;font-family:Arial,Helvetica,sans-serif;font-size:12px;line-height:18px;">Это персональное приглашение. Не пересылайте свою ссылку другим участникам.</td></tr>
</table>
<!--[if mso]></td></tr></table><![endif]-->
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

fn encoded_subject(subject: &str) -> String {
    let mut words = Vec::new();
    let mut chunk = Vec::new();
    for character in subject.chars() {
        let mut encoded = [0; 4];
        let bytes = character.encode_utf8(&mut encoded).as_bytes();
        if !chunk.is_empty() && chunk.len() + bytes.len() > 45 {
            words.push(format!("=?UTF-8?B?{}?=", base64(&chunk)));
            chunk.clear();
        }
        chunk.extend_from_slice(bytes);
    }
    if !chunk.is_empty() {
        words.push(format!("=?UTF-8?B?{}?=", base64(&chunk)));
    }
    words.join("\r\n ")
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

fn append_zip_entry(
    local: &mut Vec<u8>,
    central: &mut Vec<u8>,
    filename: &[u8],
    content: &[u8],
    (dos_time, dos_date): (u16, u16),
) {
    let offset = local.len() as u32;
    let size = content.len() as u32;
    let checksum = crc32(content);
    let name_len = filename.len() as u16;
    const UTF8: u16 = 0x0800;

    push_u32(local, 0x0403_4b50);
    push_u16(local, 20);
    push_u16(local, UTF8);
    push_u16(local, 0);
    push_u16(local, dos_time);
    push_u16(local, dos_date);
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
    push_u16(central, 0); // compression method: stored
    push_u16(central, dos_time);
    push_u16(central, dos_date);
    push_u32(central, checksum);
    push_u32(central, size);
    push_u32(central, size);
    push_u16(central, name_len);
    push_u16(central, 0); // extra field length
    push_u16(central, 0); // file comment length
    push_u16(central, 0); // disk number start
    push_u16(central, 0); // internal file attributes
    push_u32(central, 0); // external file attributes
    push_u32(central, offset);
    central.extend_from_slice(filename);
}

#[cfg(target_arch = "wasm32")]
fn dos_timestamp() -> (u16, u16) {
    let now = js_sys::Date::new_0();
    dos_datetime(
        now.get_full_year() as u16,
        now.get_month() as u16 + 1,
        now.get_date() as u16,
        now.get_hours() as u16,
        now.get_minutes() as u16,
        now.get_seconds() as u16,
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn dos_timestamp() -> (u16, u16) {
    // Native unit tests have no browser clock; use the earliest valid DOS timestamp.
    dos_datetime(1980, 1, 1, 0, 0, 0)
}

fn dos_datetime(
    year: u16,
    month: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
) -> (u16, u16) {
    let year = year.clamp(1980, 2107);
    let month = month.clamp(1, 12);
    let day = day.clamp(1, 31);
    let time = (hour.min(23) << 11) | (minute.min(59) << 5) | (second.min(59) / 2);
    let date = ((year - 1980) << 9) | (month << 5) | day;
    (time, date)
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
    use super::{
        base64, base64_lines, dos_datetime, encoded_subject, html_escape, invitation_email,
        invitation_html, invitations_zip, invitations_zip_at,
    };
    use crate::models::InvitationLink;

    fn decode_base64(input: &str) -> Vec<u8> {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut output = Vec::with_capacity(input.len() * 3 / 4);
        let mut chunk = [0_u8; 4];
        let mut length = 0;

        for byte in input.bytes().filter(|byte| !byte.is_ascii_whitespace()) {
            chunk[length] = if byte == b'=' {
                64
            } else {
                TABLE
                    .iter()
                    .position(|candidate| *candidate == byte)
                    .expect("valid base64 character") as u8
            };
            length += 1;

            if length == 4 {
                output.push((chunk[0] << 2) | (chunk[1] >> 4));
                if chunk[2] != 64 {
                    output.push((chunk[1] << 4) | (chunk[2] >> 2));
                }
                if chunk[3] != 64 {
                    output.push((chunk[2] << 6) | chunk[3]);
                }
                length = 0;
            }
        }

        assert_eq!(length, 0, "base64 input must contain complete quartets");
        output
    }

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
    fn email_has_one_personalized_golden_cta() {
        let campaign_name = "Команда редких заболеваний";
        let personal_url = "https://congratis.online/#invite=secret";
        let html = invitation_html(campaign_name, 7, personal_url);
        let email = invitation_email(campaign_name, 7, personal_url);
        assert!(html.contains(personal_url));
        assert!(html.contains("#d9b96e"));
        assert!(html.contains("Команда редких заболеваний"));
        assert!(!html.contains("Congratis"));
        assert!(html.contains("bgcolor=\"#0b2a24\""));
        assert!(html.contains("background-color:#123b32"));
        assert!(html.contains("❄　✧　❅"));
        assert!(!email.contains("Congratis"));
        assert!(html.contains("Как принять участие"));
        assert!(html.contains("три победителя"));
        let plain_part = email
            .split_once(
                "Content-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n",
            )
            .expect("plain-text MIME part")
            .1
            .split_once("\r\n--campaign-invitation-alternative")
            .expect("plain-text MIME boundary")
            .0;
        let plain = String::from_utf8(decode_base64(plain_part)).expect("UTF-8 plain-text body");
        assert!(plain.contains("Новогодней елке добрых пожеланий"));
        assert!(html.contains("Открыть елку"));
        assert!(html.contains("<svg"));
        assert!(html.contains("aria-label=\"Новогодняя елка\""));
        assert_eq!(html.matches("Открыть елку").count(), 2);
        assert!(!html.contains("Перейти к своему шару"));
        assert!(email.contains("multipart/related"));
        assert!(email.contains("multipart/alternative"));
        assert!(email.contains("Content-ID: <email-banner>"));
        assert!(email.contains("Content-Disposition: inline"));
        assert!(html.contains("cid:email-banner"));
        let attachment_marker = "Content-ID: <email-banner>\r\nContent-Disposition: inline; filename=\"email_banner.jpg\"\r\n\r\n";
        let (_, attachment_body) = email
            .split_once(attachment_marker)
            .expect("CID attachment headers");
        let (attachment_body, _) = attachment_body
            .split_once("\r\n--campaign-invitation-related--\r\n")
            .expect("related MIME closing boundary");
        assert_eq!(
            attachment_body,
            base64_lines(include_bytes!("../../../../frontend/email_banner.jpg"))
        );
        assert!(attachment_body.lines().all(|line| line.len() <= 76));
        assert!(html.contains("<img src=\"cid:email-banner\""));
        assert!(html.contains("alt=\"Иллюстрация к кампании"));
        assert!(!html.contains("<v:"));
        assert!(!html.contains("background-image"));
        assert!(html.contains("<o:PixelsPerInch>96</o:PixelsPerInch>"));
        let banner = html.find("cid:email-banner").expect("banner image");
        let heading = html.find("<h1").expect("campaign heading");
        assert!(banner < heading, "banner sits above the campaign heading");
        assert!(html.contains("bgcolor=\"#123b32\""));
        assert!(email.contains("X-Unsent: 1"));
        assert!(!email.contains("To:"));
    }

    #[test]
    fn encoded_subject_words_respect_rfc2047_length_limit() {
        let subject = encoded_subject("Приглашение: Команда редких заболеваний");
        let words = subject.split_whitespace().collect::<Vec<_>>();
        assert!(words.len() > 1);
        assert!(words.iter().all(|word| word.len() <= 75));
        assert!(words
            .iter()
            .all(|word| word.starts_with("=?UTF-8?B?") && word.ends_with("?=")));
    }

    #[test]
    fn dos_timestamp_encodes_a_valid_calendar_time() {
        let (time, date) = dos_datetime(2026, 12, 7, 21, 17, 59);
        assert_eq!(time, (21 << 11) | (17 << 5) | 29);
        assert_eq!(date, ((2026 - 1980) << 9) | (12 << 5) | 7);
        let (time, date) = dos_datetime(1970, 0, 0, 25, 61, 61);
        assert_eq!(time, (23 << 11) | (59 << 5) | 29);
        assert_eq!(date, (1 << 5) | 1);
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
        let archive = invitations_zip("Команда редких заболеваний", &links);
        assert!(archive.starts_with(b"PK\x03\x04"));
        assert!(archive
            .windows(4)
            .any(|window| window == &[0x50, 0x4b, 0x05, 0x06]));
        let names = String::from_utf8_lossy(&archive);
        assert!(names.contains("Шар-01.eml"));
        assert!(names.contains("Шар-12.eml"));
    }

    fn u16_at(bytes: &[u8], at: usize) -> usize {
        usize::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]))
    }

    fn u32_at(bytes: &[u8], at: usize) -> usize {
        u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize
    }

    /// Проходит архив так же, как распаковщик: конец каталога → записи
    /// центрального каталога → локальные заголовки по указанным смещениям.
    #[test]
    fn zip_central_directory_is_structurally_valid() {
        let links: Vec<InvitationLink> = [1_i16, 12, 35]
            .iter()
            .map(|number| InvitationLink {
                ornament_number: *number,
                url: format!("https://congratis.online/#invite={number}"),
            })
            .collect();
        // Ненулевое время: при нулевом поля method/time неразличимы.
        let timestamp = dos_datetime(2026, 12, 8, 13, 51, 56);
        assert_ne!(timestamp.0, 0);
        let archive = invitations_zip_at("Команда редких заболеваний", &links, timestamp);

        let eocd = archive.len() - 22;
        assert_eq!(&archive[eocd..eocd + 4], b"PK\x05\x06");
        assert_eq!(u16_at(&archive, eocd + 10), links.len());
        let central_size = u32_at(&archive, eocd + 12);
        let central_offset = u32_at(&archive, eocd + 16);
        assert_eq!(central_offset + central_size, eocd);

        let mut cursor = central_offset;
        for link in &links {
            assert_eq!(&archive[cursor..cursor + 4], b"PK\x01\x02");
            // Версия, флаги, метод, время, дата и CRC должны совпадать с локальным заголовком.
            let local_offset_early = u32_at(&archive, cursor + 42);
            assert_eq!(u16_at(&archive, cursor + 10), 0, "method must be stored");
            assert_eq!(
                u16_at(&archive, cursor + 8),
                u16_at(&archive, local_offset_early + 6)
            );
            assert_eq!(
                u16_at(&archive, cursor + 10),
                u16_at(&archive, local_offset_early + 8)
            );
            assert_eq!(u16_at(&archive, cursor + 12), usize::from(timestamp.0));
            assert_eq!(u16_at(&archive, cursor + 14), usize::from(timestamp.1));
            assert_eq!(
                u32_at(&archive, cursor + 16),
                u32_at(&archive, local_offset_early + 14)
            );
            let size = u32_at(&archive, cursor + 20);
            let name_len = u16_at(&archive, cursor + 28);
            let extra_len = u16_at(&archive, cursor + 30);
            let comment_len = u16_at(&archive, cursor + 32);
            let local_offset = u32_at(&archive, cursor + 42);
            let name = &archive[cursor + 46..cursor + 46 + name_len];
            assert_eq!(
                String::from_utf8_lossy(name),
                format!("Шар-{:02}.eml", link.ornament_number)
            );

            assert_eq!(&archive[local_offset..local_offset + 4], b"PK\x03\x04");
            assert_eq!(u32_at(&archive, local_offset + 22), size);
            let local_name_len = u16_at(&archive, local_offset + 26);
            let local_extra_len = u16_at(&archive, local_offset + 28);
            assert_eq!(local_name_len, name_len);
            assert_eq!(
                &archive[local_offset + 30..local_offset + 30 + local_name_len],
                name
            );
            let content_start = local_offset + 30 + local_name_len + local_extra_len;
            assert!(content_start + size <= central_offset);

            cursor += 46 + name_len + extra_len + comment_len;
        }
        assert_eq!(cursor, eocd);
    }
}
