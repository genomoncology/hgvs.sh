//! The gene names that may leave the computer.

/// One gene a line, sorted by its first name. The others count only in the column of the genes.
const NAMES: &str = include_str!("genes.txt");

/// Whether HGNC has a gene of this name, today or, where the service still uses it, earlier.
pub(super) fn is_gene(word: &str) -> bool {
    lookup(word).is_some()
}

/// The official gene symbol matching `word`, also allowing ASCII case differences.
pub(super) fn gene_symbol(word: &str) -> Option<&'static str> {
    lookup(word)
        .or_else(|| {
            word.is_ascii()
                .then(|| word.to_ascii_uppercase())
                .filter(|upper| upper != word)
                .and_then(|upper| lookup(&upper))
        })
        .and_then(|line| line.split(' ').next())
}

/// Every name with the first one of its line, sorted by its key.
#[expect(clippy::disallowed_types, reason = "Sorted once, when needed")]
static ALL: std::sync::LazyLock<Vec<(&str, &str)>> = std::sync::LazyLock::new(|| {
    let lines = NAMES.lines().filter(|line| !line.starts_with('#'));
    let names = lines.flat_map(|line| {
        let gene = line.split(' ').next().unwrap_or_default();
        line.split(' ')
            .map(move |name| (name.trim_end_matches('*'), gene))
    });
    let mut all: Vec<_> = names.collect();
    all.sort_by(|(one, _), (other, _)| key(one).cmp(key(other)));
    all
});

/// A name without regard to capitals and hyphens.
fn key(name: &str) -> impl Iterator<Item = u8> {
    let bytes = name.bytes().filter(|byte| *byte != b'-');
    bytes.map(|byte| byte.to_ascii_lowercase())
}

/// Whether a word is the official symbol of a gene, or was one.
pub(super) fn is_or_was_official(word: &str) -> bool {
    is_gene(word) || NAMES.contains(&format!(" {}*", word.replace('-', "")))
}

/// The genes that a name can mean in their column, up to six of them, if there are several.
pub(super) fn can_mean(name: &str) -> Option<String> {
    let mut genes = genes_called(name, true);
    let more = genes.split_off(genes.len().min(6)).len();
    let genes = (genes.len() > 1).then(|| genes.join(" or "))?;
    let more = (more > 0).then(|| format!(" and {more} more"));
    Some(format!("can mean {genes}{}", more.unwrap_or_default()))
}

/// Whether a name was the official one of a gene that got a number, as `GBA` was of *GBA1*.
pub(super) fn got_number(name: &str, gene: &str) -> bool {
    let old = name.replace('-', "").to_ascii_uppercase();
    let names = lookup(gene).unwrap_or_default().replace('-', "");
    let (today, others) = names.split_once(' ').unwrap_or_default();
    let number = today.strip_prefix(&old).unwrap_or_default();
    number.parse::<u16>().is_ok() && others.split(' ').any(|name| name == format!("{old}*"))
}

/// The genes that a word can mean in their column. `Eric` and `end` are other names too, so a word of
/// letters that `is_alone` needs its capitals.
pub(super) fn genes_called(word: &str, is_alone: bool) -> Vec<&'static str> {
    let from = ALL.partition_point(|(name, _)| key(name).lt(key(word)));
    let hits = ALL.iter().skip(from);
    let hits: Vec<_> = hits
        .take_while(|(name, _)| key(name).eq(key(word)))
        .collect();
    // A name that another gene lists too isn't official any more, such as C9orf16.
    let is_old = |gene: &str| {
        let mut others = hits.iter().filter(|(_, other)| *other != gene);
        others.any(|(name, _)| name.eq_ignore_ascii_case(gene))
    };
    let genes = hits.iter().map(|(_, gene)| *gene);
    let mut genes: Vec<_> = genes.filter(|gene| !is_old(gene)).collect();
    genes.dedup();
    if let Some(today) = genes.iter().find(|gene| gene.eq_ignore_ascii_case(word)) {
        return vec![*today];
    }
    let is_word = word.bytes().all(|byte| byte.is_ascii_alphabetic());
    let is_unsure = is_alone && is_word && word.to_ascii_uppercase() != word;
    if is_unsure && hits.iter().all(|(name, _)| *name != word) {
        genes.clear();
    }
    genes
}

fn lookup(word: &str) -> Option<&'static str> {
    if word.is_empty() || word.contains(['\n', '#']) {
        return None;
    }
    let (mut low, mut high) = (0, NAMES.len());
    while low < high {
        let middle = low + (high - low) / 2;
        let before = NAMES.get(..middle).and_then(|text| text.rfind('\n'));
        let start = before.map_or(0, |at| at + 1);
        let rest = NAMES.get(start..).unwrap_or_default();
        let line = rest.split('\n').next().unwrap_or_default();
        let name = line.split(' ').next().unwrap_or_default();
        match name.cmp(word) {
            std::cmp::Ordering::Equal => return Some(line),
            std::cmp::Ordering::Less => low = start + line.len() + 1,
            std::cmp::Ordering::Greater => high = start,
        }
    }
    None
}
