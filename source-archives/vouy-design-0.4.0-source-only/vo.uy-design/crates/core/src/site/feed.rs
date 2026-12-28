//! An RSS feed for each collection whose entries have pages.

use vds_doc::Document;

use super::collections::{address_of, feed_date, summary, title_of, value};
use super::html::escape;
use super::plan::all_pages;

/// Entries in a feed, the newest first.
const MOST: usize = 50;

pub struct Feed {
    pub title: String,
    pub path: String,
    pub text: String,
}

/// Feeds need full addresses, so there are none without the address of the site.
pub fn feeds(doc: &Document) -> Vec<Feed> {
    let (site, address) = (&doc.site, &doc.site.address);
    let pages = all_pages(doc);
    let mut out: Vec<Feed> = Vec::new();
    for c in site.collections.iter().filter(|c| !address.is_empty() && !c.entries.is_empty() && pages.iter().any(|p| c.template == Some(p.frame))) {
        let base = if c.slug.is_empty() { String::new() } else { format!("{}/", c.slug) };
        let path = format!("{base}feed.xml");
        if out.iter().any(|f| f.path == path) {
            continue;
        }
        let title = if site.name.is_empty() { c.name.clone() } else { format!("{}: {}", site.name, c.name) };
        let mut entries: Vec<_> = c.entries.iter().collect();
        entries.sort_by(|a, b| value(c, b, "date").cmp(value(c, a, "date")));
        let mut items = String::new();
        for e in entries.into_iter().take(MOST) {
            let link = escape(&format!("{address}{}.html", address_of(c, e)));
            items.push_str(&format!("    <item>\n      <title>{}</title>\n      <link>{link}</link>\n      <guid>{link}</guid>\n", escape(title_of(c, e))));
            if let Some(d) = feed_date(value(c, e, "date")) {
                items.push_str(&format!("      <pubDate>{d}</pubDate>\n"));
            }
            items.push_str(&format!("      <description>{}</description>\n    </item>\n", escape(&summary(c, e))));
        }
        let text = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<rss version=\"2.0\">\n  <channel>\n    <title>{0}</title>\n    <link>{1}</link>\n    <description>{0}</description>\n{items}  </channel>\n</rss>\n",
            escape(&title),
            escape(address)
        );
        out.push(Feed { title, path, text });
    }
    out
}
