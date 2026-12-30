//! AMNIBUS's pages (research/m2-sites.md). Anything that can't be read fails the whole page.

use std::collections::HashSet;

use anyhow::{Context, bail, ensure};
use html5gum::{DefaultEmitter, StartTag, Token, Tokenizer};
use rainbowshoes_domain::crawl::SiteSign;
use serde_json::Value;

use super::{Item, Listing, SiteWork};
use crate::masters::clean_text;

/// The scope of every offer, and the site's name in the database.
pub const SITE: &str = "amnibus";
/// Where the shop is.
pub const BASE_URL: &str = "https://amnibus.com";
/// How many products one page of a work's listing holds.
pub const PAGE_SIZE: u32 = 50;

/// The most entries one page is read with.
const MOST_ENTRIES: usize = 500;
/// A longer work classification or ID list names no work and no listing. A work's name holds 200
/// characters at most, and the classification adds words around it.
const LONGEST_TITLE: usize = 400;
const LONGEST_IDS: usize = 200;

/// The address people see for a product.
pub fn product_url(id: &str) -> String {
    format!("{BASE_URL}/products/detail/{id}")
}

/// The new arrivals: a JSON list in an attribute of the page.
pub fn new_arrivals(html: &str) -> anyhow::Result<Listing> {
    let mut list = None;
    for token in tokens(html) {
        if let Token::StartTag(tag) = token
            && attribute(&tag, "id").as_deref() == Some("new-arrivals")
        {
            list = attribute(&tag, "data-items");
            break;
        }
    }
    let list = list.context("the page has no list of new arrivals")?;
    let entries: Vec<Value> =
        serde_json::from_str(&list).context("the list is not a JSON array")?;
    ensure!(entries.len() <= MOST_ENTRIES, "the list is too long");
    let items = entries
        .iter()
        .enumerate()
        .map(|(position, entry)| {
            arrival(entry).with_context(|| format!("entry {position} of the list is unreadable"))
        })
        .collect::<anyhow::Result<_>>()?;
    Ok(Listing { items, total: None })
}

fn arrival(entry: &Value) -> anyhow::Result<Item> {
    let id = match &entry["id"] {
        Value::Number(number) => number
            .as_u64()
            .context("the ID is not a number")?
            .to_string(),
        Value::String(id) => digits(id)?,
        _ => bail!("there is no ID"),
    };
    let name = text(entry["name"].as_str().context("there is no name")?)?;
    let code = entry["salesStatus"]
        .as_str()
        .filter(|code| !code.trim().is_empty())
        .context("there is no status")?;
    let discontinued = entry["isDiscontinued"]
        .as_bool()
        .context("there is no discontinued flag")?;
    let price = match entry
        .get("getPriceIncTaxMin")
        .context("there is no price")?
    {
        Value::Null => None,
        price => Some(
            price
                .as_u64()
                .and_then(|price| i32::try_from(price).ok())
                .context("the price is not a number of yen")?,
        ),
    };
    let title = optional_text(&entry["artworkTitle"])?
        .filter(|title| title.chars().count() <= LONGEST_TITLE);
    let title_ids =
        optional_text(&entry["artworkTitleIds"])?.filter(|ids| ids.len() <= LONGEST_IDS);
    let work = match (&title, title_ids) {
        (Some(title), Some(title_ids)) if is_id_list(&title_ids) => Some(SiteWork {
            title_ids,
            title: title.clone(),
        }),
        _ => None,
    };
    Ok(Item {
        id,
        name,
        sign: SiteSign::Code {
            code: code.to_owned(),
            discontinued,
        },
        labels: title.as_deref().map(work_labels).unwrap_or_default(),
        price,
        work,
    })
}

/// What a product's own page says: the ID it names and the text about the product.
#[derive(Debug)]
pub struct Detail {
    pub product_id: String,
    pub text: String,
}

/// Elements whose content starts and ends a line.
const BLOCKS: [&str; 41] = [
    "address",
    "article",
    "aside",
    "blockquote",
    "br",
    "caption",
    "dd",
    "details",
    "dialog",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "legend",
    "li",
    "main",
    "menu",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "summary",
    "table",
    "tbody",
    "tfoot",
    "thead",
    "tr",
    "ul",
];

/// A product's own page: the ID at the end of `og:url`, and the whole block of the description
/// but the company's, one line to each block element. No image is read, nor its text.
pub fn product_page(html: &str) -> anyhow::Result<Detail> {
    let mut product_id = None;
    let mut text = String::new();
    // How many `div`s of the description are open; 0 before it and after it.
    let mut in_note = 0_usize;
    // The `div` of the description that the company's block is, when inside it.
    let mut company = None;
    let mut in_code = false;
    // How many `template`s are open. Nothing in one is part of the page, whatever it looks like.
    let mut in_template = 0_usize;
    let mut found = false;
    for token in tokens(html) {
        match token {
            Token::StartTag(tag) if tag.name.as_slice() == b"template" => in_template += 1,
            Token::EndTag(tag) if tag.name.as_slice() == b"template" => {
                in_template = in_template.saturating_sub(1);
            }
            _ if in_template > 0 => {}
            Token::StartTag(tag) => {
                let name = tag.name.as_slice();
                if name == b"meta" && attribute(&tag, "property").as_deref() == Some("og:url") {
                    let address = attribute(&tag, "content").context("og:url has no address")?;
                    let (_, id) = address
                        .rsplit_once("/products/detail/")
                        .context("og:url doesn't name a product")?;
                    ensure!(!id.is_empty(), "og:url names no product");
                    product_id = Some(digits(id)?);
                }
                if is_not_shown(name) {
                    in_code = true;
                }
                if name == b"div" {
                    if in_note > 0 {
                        in_note += 1;
                        if company.is_none() && has_class(&tag, "detailCompany") {
                            // What is before the company's block ends its line.
                            separate(&mut text, name);
                            company = Some(in_note);
                        }
                    } else if !found && has_class(&tag, "detailNote") {
                        in_note = 1;
                        found = true;
                    }
                }
                if in_note > 0 && company.is_none() {
                    separate(&mut text, name);
                }
            }
            Token::String(string) => {
                if in_note > 0 && company.is_none() && !in_code {
                    // A line break in the source is a space on the page.
                    text.extend(
                        String::from_utf8_lossy(&string)
                            .chars()
                            .map(|c| if c.is_ascii_whitespace() { ' ' } else { c }),
                    );
                }
            }
            Token::EndTag(tag) => {
                let name = tag.name.as_slice();
                if is_not_shown(name) {
                    in_code = false;
                }
                if in_note > 0 && company.is_none() {
                    separate(&mut text, name);
                }
                if name == b"div" && in_note > 0 {
                    if company == Some(in_note) {
                        separate(&mut text, name);
                        company = None;
                    }
                    in_note -= 1;
                }
            }
            _ => {}
        }
    }
    ensure!(found, "the page has no block of the description");
    ensure!(in_note == 0, "the page ends inside the description");
    let product_id = product_id.context("the page doesn't name its product")?;
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            let words: Vec<&str> = line.split(' ').filter(|word| !word.is_empty()).collect();
            words.join(" ")
        })
        .filter(|line| !line.is_empty())
        .collect();
    Ok(Detail {
        product_id,
        text: lines.join("\n"),
    })
}

/// Whether a browser with scripts shows none of what the element holds.
fn is_not_shown(name: &[u8]) -> bool {
    matches!(name, b"script" | b"style" | b"noscript" | b"iframe")
}

/// What the start or the end of an element puts between two texts.
fn separate(text: &mut String, name: &[u8]) {
    if BLOCKS.iter().any(|block| block.as_bytes() == name) {
        text.push('\n');
    } else if matches!(name, b"td" | b"th") {
        text.push(' ');
    }
}

/// What is being collected of one card.
#[derive(Default)]
struct Card {
    id: Option<String>,
    name: Option<String>,
    status: Option<String>,
    prices: Vec<String>,
}

/// The element whose text is being collected.
#[derive(Clone, Copy)]
enum Field {
    Name,
    Price,
    Status,
    Total,
}

/// One page of the listing of a work, `title` being what the new arrivals call that work.
pub fn work_page(html: &str, title: &str, page: u32) -> anyhow::Result<Listing> {
    let labels = work_labels(title);
    let mut items = Vec::new();
    let mut total = None;
    let mut card: Option<Card> = None;
    let mut in_status = false;
    // How many `div`s of the block of cards are open. A card elsewhere is not of this listing.
    let mut in_cards = 0_usize;
    let mut field: Option<(Field, &str, String)> = None;
    for token in tokens(html) {
        match token {
            Token::StartTag(tag) => {
                if attribute(&tag, "id").as_deref() == Some("total-count") {
                    field = Some((Field::Total, "span", String::new()));
                    continue;
                }
                if tag.name.as_slice() == b"div" && (in_cards > 0 || has_class(&tag, "itemCards")) {
                    in_cards += 1;
                }
                if tag.name.as_slice() == b"a" && has_class(&tag, "itemCard") && in_cards > 0 {
                    ensure!(card.is_none(), "a card starts inside a card");
                    let href = attribute(&tag, "href").context("a card has no address")?;
                    let (_, id) = href
                        .rsplit_once("/products/detail/")
                        .context("a card doesn't lead to a product")?;
                    // Unlike the new arrivals, a card without an ID is a page read wrongly.
                    ensure!(!id.is_empty(), "a card leads to no product");
                    card = Some(Card {
                        id: Some(digits(id)?),
                        ..Card::default()
                    });
                    in_status = false;
                } else if card.is_some() {
                    if has_class(&tag, "itemCard__desc--title") {
                        field = Some((Field::Name, "p", String::new()));
                    } else if has_class(&tag, "itemCard__price--incTax") {
                        field = Some((Field::Price, "p", String::new()));
                    } else if has_class(&tag, "itemCard__status") {
                        in_status = true;
                    } else if in_status && tag.name.as_slice() == b"p" {
                        field = Some((Field::Status, "p", String::new()));
                    }
                }
            }
            Token::String(string) => {
                if let Some((_, _, collected)) = &mut field {
                    collected.push_str(&String::from_utf8_lossy(&string));
                }
            }
            Token::EndTag(tag) => {
                // A status is read only from inside its own block.
                if tag.name.as_slice() == b"div" {
                    in_status = false;
                    in_cards = in_cards.saturating_sub(1);
                }
                if let Some((kind, _, collected)) =
                    field.take_if(|(_, end, _)| tag.name.as_slice() == end.as_bytes())
                {
                    match (kind, &mut card) {
                        (Field::Total, _) => total = Some(number(&collected)?),
                        (Field::Name, Some(card)) => card.name = Some(collected),
                        (Field::Price, Some(card)) => card.prices.push(collected),
                        (Field::Status, Some(card)) => {
                            card.status = Some(collected);
                            in_status = false;
                        }
                        (_, None) => {}
                    }
                } else if tag.name.as_slice() == b"a"
                    && let Some(card) = card.take()
                {
                    let position = items.len();
                    items.push(listed_card(card, &labels).with_context(|| {
                        format!("card {position} of the listing is unreadable")
                    })?);
                }
            }
            _ => {}
        }
    }
    ensure!(card.is_none(), "the page ends inside a card");
    let total: u32 = total.context("the page doesn't say how many products there are")?;
    // A product that isn't laid out as a card would otherwise be left out without a word.
    let before = page.saturating_sub(1).saturating_mul(PAGE_SIZE);
    let expected = total.saturating_sub(before).min(PAGE_SIZE);
    ensure!(
        u32::try_from(items.len()) == Ok(expected),
        "the page shows {} of the {expected} products it should",
        items.len()
    );
    let ids: HashSet<&str> = items.iter().map(|item: &Item| item.id.as_str()).collect();
    ensure!(ids.len() == items.len(), "a product is shown twice");
    Ok(Listing {
        items,
        total: Some(total),
    })
}

fn listed_card(card: Card, labels: &[String]) -> anyhow::Result<Item> {
    // A card without a price would erase the one already saved.
    let price = card
        .prices
        .iter()
        .map(|price| yen(price))
        .collect::<anyhow::Result<Vec<_>>>()?
        .into_iter()
        .min()
        .context("there is no price")?;
    Ok(Item {
        id: card.id.context("there is no ID")?,
        name: text(&card.name.context("there is no name")?)?,
        sign: SiteSign::Label {
            label: Some(text(&card.status.context("there is no status")?)?)
                .filter(|label| !label.is_empty())
                .context("the status is empty")?,
        },
        labels: labels.to_vec(),
        price: Some(price),
        work: None,
    })
}

/// The work classification as it may name a work: whole, and what it quotes in 「」 or 『』.
pub fn work_labels(title: &str) -> Vec<String> {
    let whole = clean_text(title);
    if whole.chars().count() > LONGEST_TITLE {
        return Vec::new();
    }
    let mut labels = vec![whole.clone()];
    for (open, close) in [('「', '」'), ('『', '』')] {
        let mut rest = whole.as_str();
        while let Some((_, after)) = rest.split_once(open) {
            let Some((quoted, after)) = after.split_once(close) else {
                break;
            };
            labels.push(quoted.trim().to_owned());
            rest = after;
        }
    }
    labels.retain(|label| !label.is_empty());
    labels.dedup();
    labels
}

/// The number after the yen sign of a price such as "¥ 18,975（税込）".
fn yen(price: &str) -> anyhow::Result<i32> {
    let mut parts = price.split(['¥', '￥']);
    // One element holds one price.
    let (Some(_), Some(after), None) = (parts.next(), parts.next(), parts.next()) else {
        bail!("not a price: {price:?}");
    };
    // Only the one note the shop writes may follow: a number or a note written another way is
    // not cut short.
    let after = after.trim();
    let end = after
        .find(|c: char| !c.is_ascii_digit() && c != ',')
        .unwrap_or(after.len());
    let (number, note) = after.split_at(end);
    // Thousands are separated in threes, if at all.
    let mut groups = number.split(',');
    let first = groups.next().map_or(0, str::len);
    let grouped =
        !number.contains(',') || ((1..=3).contains(&first) && groups.all(|group| group.len() == 3));
    ensure!(
        grouped && matches!(note.trim_start(), "" | "（税込）" | "(税込)"),
        "not a price: {price:?}"
    );
    number
        .replace(',', "")
        .parse()
        .with_context(|| format!("not a price: {price:?}"))
}

fn number(text: &str) -> anyhow::Result<u32> {
    let text = text.trim().replace(',', "");
    text.parse()
        .with_context(|| format!("not a number: {text:?}"))
}

fn digits(id: &str) -> anyhow::Result<String> {
    ensure!(
        id.bytes().all(|b| b.is_ascii_digit()),
        "the ID is not made of digits: {id:?}"
    );
    Ok(id.to_owned())
}

fn is_id_list(ids: &str) -> bool {
    ids.split(',')
        .all(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
}

/// PostgreSQL stores no NUL, so a text holding one can't be read.
fn text(text: &str) -> anyhow::Result<String> {
    ensure!(!text.contains('\0'), "a text holds a NUL");
    Ok(text.trim().to_owned())
}

/// A missing, null or empty text is none.
fn optional_text(value: &Value) -> anyhow::Result<Option<String>> {
    let read = match value {
        Value::Null => return Ok(None),
        value => text(value.as_str().context("a work's title or ID is not text")?)?,
    };
    Ok(Some(read).filter(|read| !read.is_empty()))
}

fn tokens(html: &str) -> impl Iterator<Item = Token> + '_ {
    let mut emitter = DefaultEmitter::default();
    // So that markup inside a script is not read as markup.
    emitter.naively_switch_states(true);
    Tokenizer::new_with_emitter(html, emitter).map(|token| {
        // Reading from a string can't fail.
        let Ok(token) = token;
        token
    })
}

fn attribute(tag: &StartTag<()>, name: &str) -> Option<String> {
    let value = tag.attributes.get(name.as_bytes())?;
    Some(String::from_utf8_lossy(value).into_owned())
}

fn has_class(tag: &StartTag<()>, class: &str) -> bool {
    attribute(tag, "class")
        .is_some_and(|classes| classes.split_ascii_whitespace().any(|c| c == class))
}
