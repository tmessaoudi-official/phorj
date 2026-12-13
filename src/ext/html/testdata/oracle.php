<?php
// The parity oracle of `src/ext/html/tests.rs` (G8, 2026-12-13): PHP's own `Dom\HTMLDocument` (lexbor) parses each
// case of cases.html, and this walk (the same tables as `src/ext/html/text.rs`) prints every element in preorder,
// the document's visible text and each element's. The Rust test prints the same lines from html5ever's tree and
// compares them with expected.txt, so a difference between the two parsers' trees fails it.
// Regenerate (PHP 8.6 and the 8.5 floor give the same bytes):
//   php -n -d extension=dom src/ext/html/testdata/oracle.php < src/ext/html/testdata/cases.html \
//     > src/ext/html/testdata/expected.txt
const SKIP = ['noscript' => 1, 'script' => 1, 'style' => 1, 'template' => 1];
const BOUNDARY = ['address', 'article', 'aside', 'blockquote', 'body', 'br', 'caption', 'center', 'col', 'colgroup', 'dd',
    'details', 'dialog', 'dir', 'div', 'dl', 'dt', 'fieldset', 'figcaption', 'figure', 'footer', 'form',
    'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'header', 'hgroup', 'hr', 'html', 'legend', 'li',
    'listing', 'main', 'menu', 'nav', 'ol', 'optgroup', 'option', 'p', 'plaintext', 'pre', 'search', 'section', 'summary',
    'table', 'tbody', 'td', 'tfoot', 'th', 'thead', 'tr', 'ul', 'xmp'];
const WS = '/[\x{9}-\x{D}\x{20}\x{85}\x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}]+/u';

function visible(\Dom\Node $root): string {
    static $block = null;
    $block ??= array_fill_keys(BOUNDARY, 1);
    $raw = '';
    $stack = [$root];
    while ($stack) {
        $n = array_pop($stack);
        if ($n === null) { $raw .= ' '; continue; }
        if ($n instanceof \Dom\Text) { $raw .= $n->data; continue; }
        if ($n instanceof \Dom\Element) {
            $html = $n->namespaceURI === 'http://www.w3.org/1999/xhtml';
            if ($html && isset(SKIP[$n->localName])) continue;
            if ($html && isset($block[$n->localName])) { $raw .= ' '; $stack[] = null; }
        }
        for ($c = $n->lastChild; $c !== null; $c = $c->previousSibling) $stack[] = $c;
    }
    return implode(' ', preg_split(WS, $raw, -1, PREG_SPLIT_NO_EMPTY));
}

$input = stream_get_contents(STDIN);
foreach (explode("\n=====\n", $input) as $i => $case) {
    $doc = \Dom\HTMLDocument::createFromString($case, LIBXML_NOERROR, 'UTF-8');
    $els = iterator_to_array($doc->getElementsByTagName('*'));
    echo "#$i elements: ", implode(',', array_map(fn($e) => $e->localName, $els)), "\n";
    echo "#$i text: [", visible($doc), "]\n";
    foreach ($els as $k => $e) echo "#$i $k: [", visible($e), "]\n";
}
