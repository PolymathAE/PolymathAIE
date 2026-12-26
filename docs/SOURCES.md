# Sources register

One entry per source adapter. Scraped sources are not enabled.

| Source | Access method | Terms of use | Rate limits | Content license / attribution | Default on? |
|---|---|---|---|---|---|
| local | Read UTF-8 `.txt` files from a user directory | User-owned files | None | User-owned | Yes |
| wikipedia | MediaWiki search + extracts API | https://foundation.wikimedia.org/wiki/Policy:Terms_of_Use | Polite UA, cache, 2 rps | CC BY-SA 4.0, show title and link | Opt-in |
| wikidata | wbsearchentities + wbgetentities | https://www.wikidata.org/wiki/Wikidata:Data_access | Polite UA, cache | CC0 1.0 | Opt-in |
| stackexchange | Stack Exchange API 2.3 | https://stackoverflow.com/legal/api-terms-of-use | Keyless quota, cache hard | CC BY-SA 4.0 | Opt-in |
| github | GitHub issues search API | https://docs.github.com/en/site-policy/github-terms/github-terms-of-service | Unauthenticated search quota | Per repository | Opt-in |
| hackernews | Algolia HN search API | https://github.com/HackerNews/API | Polite UA, cache | Story metadata; linked pages vary | Opt-in |
| arxiv | arXiv Atom API | https://info.arxiv.org/help/api/tou.html | Polite UA, cache | arXiv license per paper | Opt-in |
| docs | MDN search API and docs.rs search | MDN and docs.rs terms | Polite UA, cache | MDN CC BY-SA; crate docs vary | Opt-in |
