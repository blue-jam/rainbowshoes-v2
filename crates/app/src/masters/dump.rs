//! Character names from Japanese Wikipedia's database dump
//! (`jawiki-latest-pages-articles.xml.bz2`). The dump is decompressed and read as it arrives:
//! nothing goes to disk, and only the names found in it are kept in memory.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{self, BufRead, BufReader, Read};
use std::sync::Arc;

use anyhow::{Context, bail, ensure};
use bytes::Bytes;
use bzip2::read::MultiBzDecoder;
use quick_xml::Reader;
use quick_xml::events::{BytesRef, BytesStart, Event};
use tokio::sync::mpsc;

use super::http::PoliteClient;
use super::wikitext::{self, Article, Page};

/// The downloaded chunks that may wait for the reader. A full queue pauses the download.
const QUEUE: usize = 64;
/// How often the progress is logged, in compressed bytes.
const PROGRESS_EVERY: u64 = 500 * 1024 * 1024;

/// What one pass over the dump found.
#[derive(Debug, Default)]
pub struct Found {
    /// Wanted articles, read for their character sections.
    pub works: HashMap<String, Article>,
    /// Every character-list article, by its title. Ordered, so that runs agree on which entry of
    /// a key comes first.
    pub lists: BTreeMap<String, Article>,
    /// Redirects from a wanted or character-list title.
    pub redirects: HashMap<String, String>,
    /// The redirects among `redirects` that lead to a section of their target.
    pub to_sections: HashSet<String>,
    /// Targets of wanted titles' redirects, read like wanted articles. Only a target that comes
    /// later in the dump is found: the dump is read once.
    followed: HashSet<String>,
    /// What tells this dump from other dumps.
    pub version: Option<String>,
}

impl Found {
    /// The title that holds what `title` names.
    pub fn target<'a>(&'a self, title: &'a str) -> &'a str {
        self.redirects.get(title).map_or(title, String::as_str)
    }
}

/// Reads the whole dump once. Fails unless it arrived complete.
pub async fn scan(
    client: &PoliteClient,
    url: &str,
    wanted: HashSet<String>,
    agencies: HashSet<String>,
) -> anyhow::Result<Found> {
    let mut download = client.download(url).await?;
    let (sender, receiver) = mpsc::channel(QUEUE);
    let wanted = Arc::new(wanted);
    let agencies = Arc::new(agencies);
    // Decompressing and parsing keep one core busy for minutes, so they get their own thread.
    let reading = tokio::task::spawn_blocking(move || {
        let chunks = Chunks {
            receiver,
            current: Bytes::new(),
        };
        read(
            BufReader::new(MultiBzDecoder::new(chunks)),
            &wanted,
            &agencies,
        )
    });
    let mut reported = 0;
    let downloaded = loop {
        match download.next_chunk().await {
            Ok(Some(chunk)) => {
                if sender.send(chunk).await.is_err() {
                    // The reader stopped: its result says why.
                    break Ok(());
                }
                if download.received() - reported >= PROGRESS_EVERY {
                    reported = download.received();
                    tracing::info!(
                        megabytes = reported / 1_048_576,
                        "Reading the Wikipedia dump"
                    );
                }
            }
            Ok(None) => break Ok(()),
            Err(error) => break Err(error),
        }
    };
    drop(sender);
    let found = reading.await.context("the dump reader stopped")?;
    // A broken download also truncates what the reader saw, so it is the error to report.
    downloaded?;
    let mut found = found?;
    found.version = download.version().map(str::to_owned);
    Ok(found)
}

/// The downloaded chunks as one stream, for the decompressor.
struct Chunks {
    receiver: mpsc::Receiver<Bytes>,
    current: Bytes,
}

impl Read for Chunks {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while self.current.is_empty() {
            match self.receiver.blocking_recv() {
                Some(chunk) => self.current = chunk,
                None => return Ok(0),
            }
        }
        let length = out.len().min(self.current.len());
        out[..length].copy_from_slice(&self.current.split_to(length));
        Ok(length)
    }
}

/// One `<page>` as far as it has been read.
#[derive(Default)]
struct Entry {
    title: String,
    namespace: String,
    redirect: Option<String>,
    text: String,
}

#[derive(Clone, Copy)]
enum Field {
    Title,
    Namespace,
    Text,
}

fn read(
    input: impl BufRead,
    wanted: &HashSet<String>,
    agencies: &HashSet<String>,
) -> anyhow::Result<Found> {
    let mut reader = Reader::from_reader(input);
    let mut buffer = Vec::new();
    let mut found = Found::default();
    let mut page = Entry::default();
    let mut field = None;
    loop {
        buffer.clear();
        match reader
            .read_event_into(&mut buffer)
            .context("reading the dump")?
        {
            Event::Start(tag) => match tag.local_name().as_ref() {
                "page" => page = Entry::default(),
                "title" => field = Some(Field::Title),
                "ns" => field = Some(Field::Namespace),
                // The title and namespace come first, so other pages' text is never kept.
                "text" if is_read(&page, wanted, agencies, &found.followed) => {
                    field = Some(Field::Text)
                }
                "redirect" => page.redirect = redirect_target(&tag)?,
                _ => {}
            },
            Event::Empty(tag) if tag.local_name().as_ref() == "redirect" => {
                page.redirect = redirect_target(&tag)?;
            }
            Event::Text(text) => {
                if let Some(into) = field.map(|field| page.field(field)) {
                    into.push_str(&text.xml10_content());
                }
            }
            Event::GeneralRef(reference) => {
                if let Some(into) = field.map(|field| page.field(field)) {
                    into.push(character(&reference)?);
                }
            }
            Event::End(tag) => match tag.local_name().as_ref() {
                "title" | "ns" | "text" => field = None,
                "page" => keep(&mut found, std::mem::take(&mut page), wanted, agencies),
                "mediawiki" => return Ok(found),
                _ => {}
            },
            Event::Eof => bail!("the dump ended before it was complete"),
            _ => {}
        }
    }
}

impl Entry {
    fn field(&mut self, field: Field) -> &mut String {
        match field {
            Field::Title => &mut self.title,
            Field::Namespace => &mut self.namespace,
            Field::Text => &mut self.text,
        }
    }
}

/// An article (namespace 0) that is wanted, is where a wanted title leads, or lists characters.
fn is_read(
    page: &Entry,
    wanted: &HashSet<String>,
    agencies: &HashSet<String>,
    followed: &HashSet<String>,
) -> bool {
    page.namespace == "0"
        && (wanted.contains(&page.title)
            || agencies.contains(&page.title)
            || followed.contains(&page.title)
            || wikitext::is_character_page(&page.title))
}

fn keep(found: &mut Found, page: Entry, wanted: &HashSet<String>, agencies: &HashSet<String>) {
    if !is_read(&page, wanted, agencies, &found.followed) {
        return;
    }
    if let Some(target) = page.redirect {
        // A section is a part of an article about something else, too.
        if target.contains('#') || names_a_section(&page.text) {
            found.to_sections.insert(page.title.clone());
        } else if wanted.contains(&page.title) {
            found.followed.insert(target.clone());
        }
        found.redirects.insert(page.title, target);
        return;
    }
    if wikitext::is_character_page(&page.title) {
        let list = wikitext::parse(&page.text, Page::CharacterList);
        found.lists.insert(page.title.clone(), list);
    }
    if wanted.contains(&page.title) || found.followed.contains(&page.title) {
        let page_kind = if agencies.contains(&page.title) {
            Page::Agency
        } else {
            Page::Work
        };
        let article = wikitext::parse(&page.text, page_kind);
        found.works.insert(page.title, article);
    }
}

/// Whether the link in a redirect page's text, "#REDIRECT [[title#section]]", names a section.
/// The `<redirect>` element mostly gives the title alone.
fn names_a_section(text: &str) -> bool {
    let link = text.split_once("[[").map_or("", |(_, after)| after);
    let target = link.split([']', '|']).next().unwrap_or_default();
    target.contains('#')
}

fn redirect_target(tag: &BytesStart) -> anyhow::Result<Option<String>> {
    let Some(title) = tag
        .try_get_attribute("title")
        .context("reading a redirect")?
    else {
        return Ok(None);
    };
    let title = quick_xml::escape::unescape(&title.value).context("reading a redirect")?;
    Ok(Some(title.into_owned()))
}

/// What an XML reference such as `&lt;` stands for.
fn character(reference: &BytesRef) -> anyhow::Result<char> {
    if let Some(c) = reference.resolve_char_ref().context("reading the dump")? {
        return Ok(c);
    }
    let name: &str = reference;
    let c = match name {
        "lt" => '<',
        "gt" => '>',
        "amp" => '&',
        "quot" => '"',
        "apos" => '\'',
        _ => {
            ensure!(false, "the dump holds an unknown XML reference");
            ' '
        }
    };
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dump(pages: &str) -> String {
        format!("<mediawiki>\n<siteinfo><sitename>w</sitename></siteinfo>\n{pages}</mediawiki>\n")
    }

    fn page(title: &str, namespace: u8, text: &str) -> String {
        format!(
            "<page><title>{title}</title><ns>{namespace}</ns><revision>\
             <text bytes=\"1\" xml:space=\"preserve\">{text}</text></revision></page>\n"
        )
    }

    fn wanted(titles: &[&str]) -> HashSet<String> {
        titles.iter().map(|title| (*title).to_owned()).collect()
    }

    #[test]
    fn keeps_wanted_articles_and_character_lists_only() {
        let xml = dump(
            &[
                page(
                    "星&amp;月",
                    0,
                    "== 登場人物 ==\n; 一番星&lt;ref&gt;注&lt;/ref&gt;\n",
                ),
                page("星の登場人物", 0, "== 主要 ==\n; 二番星\n"),
                page("別の記事", 0, "== 登場人物 ==\n; 無関係\n"),
                page("Template:星の登場人物", 10, "; 雛形\n"),
                "<page><title>月の登場人物</title><ns>0</ns><redirect title=\"星の登場人物\" />\
             <revision><text>#REDIRECT</text></revision></page>\n"
                    .to_owned(),
            ]
            .concat(),
        );
        let found = read(xml.as_bytes(), &wanted(&["星&月"]), &HashSet::new()).unwrap();
        assert_eq!(found.works.len(), 1);
        assert_eq!(found.works["星&月"].characters[0].name, "一番星");
        assert_eq!(found.lists.keys().collect::<Vec<_>>(), ["星の登場人物"]);
        assert_eq!(found.target("月の登場人物"), "星の登場人物");
        assert_eq!(found.target("知らない題"), "知らない題");
    }

    #[test]
    fn a_redirected_article_is_read_where_it_leads_further_on() {
        // As dumps write it: the element names the page, the text also names the section.
        let redirect = |title: &str, target: &str| {
            let page = target.split('#').next().unwrap();
            format!(
                "<page><title>{title}</title><ns>0</ns><redirect title=\"{page}\" />\
                 <revision><text>#REDIRECT [[{target}]]</text></revision></page>\n"
            )
        };
        let xml = dump(
            &[
                redirect("旧題", "新題"),
                redirect("節へ", "全体#一部"),
                page("新題", 0, "== 登場人物 ==\n; 一番星\n"),
                page("全体", 0, "== 登場人物 ==\n; 二番星\n"),
            ]
            .concat(),
        );
        let found = read(xml.as_bytes(), &wanted(&["旧題", "節へ"]), &HashSet::new()).unwrap();
        assert_eq!(
            found.works[found.target("旧題")].characters[0].name,
            "一番星"
        );
        assert!(!found.works.contains_key("全体"));
        assert!(found.to_sections.contains("節へ"));
        assert!(!found.to_sections.contains("旧題"));
    }

    #[test]
    fn a_dump_cut_short_is_an_error() {
        let xml = dump(&page("星", 0, "本文"));
        let cut = &xml.as_bytes()[..xml.len() - 20];
        assert!(read(cut, &wanted(&["星"]), &HashSet::new()).is_err());
    }
}
