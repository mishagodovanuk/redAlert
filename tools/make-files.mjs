// Generates fixtures/files. All names, numbers and places are made up.
//
// Usage: node tools/make-files.mjs
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { crc32, deflateRawSync, deflateSync } from "node:zlib";

const folder = path.join(import.meta.dirname, "..", "fixtures", "files");
const bytes = (...parts) => Buffer.concat(parts.map((p) => (typeof p === "string" ? Buffer.from(p, "utf8") : Buffer.isBuffer(p) ? p : Buffer.from(p))));
const be16 = (n) => [n >> 8 & 255, n & 255];
const le16 = (n) => [n & 255, n >> 8 & 255];
const le32 = (n) => [...le16(n & 0xffff), ...le16(n >>> 16)];

/** Little-endian TIFF with EXIF fields [tag, type, values]. Types: 1 byte, 2 ASCII, 5 rational. */
function tiff(main, camera, gps) {
  const size = (fields) => 2 + fields.length * 12 + 4;
  const count = main.length + 2;
  const at = { main: 8, camera: 8 + 2 + count * 12 + 4 };
  at.gps = at.camera + size(camera);
  let free = at.gps + size(gps);
  const extra = [];
  const directory = (fields) => bytes(le16(fields.length), ...[...fields].sort((a, b) => a[0] - b[0]).map(([tag, type, v]) => {
    const data = type === 2 ? bytes(v, [0]) : type === 5 ? bytes(...v.map(([a, b]) => bytes(le32(a), le32(b)))) : type === 4 ? bytes(le32(v)) : bytes(v);
    const n = type === 5 ? v.length : type === 4 ? 1 : data.length;
    if (data.length <= 4) return bytes(le16(tag), le16(type), le32(n), data, Buffer.alloc(4 - data.length));
    const even = data.length % 2 ? bytes(data, [0]) : data;
    extra.push(even);
    free += even.length;
    return bytes(le16(tag), le16(type), le32(n), le32(free - even.length));
  }), le32(0));
  const all = [directory([...main, [0x8769, 4, at.camera], [0x8825, 4, at.gps]]), directory(camera), directory(gps)];
  return bytes("II", le16(42), le32(8), ...all, ...extra);
}

const segment = (marker, data) => bytes([0xff, marker], be16(data.length + 2), data);
const iptc = (...sets) => bytes(...sets.map(([set, text]) => { const t = bytes(text); return bytes([0x1c, 2, set], be16(t.length), t); }));
/** Minimal 1x1 JPEG. */
const DOT = bytes(
  segment(0xdb, bytes([0], Array(64).fill(1))),
  segment(0xc0, bytes([8, 0, 1, 0, 1, 1, 1, 0x11, 0])),
  segment(0xc4, bytes([0, 1], Array(15).fill(0), [0])),
  segment(0xc4, bytes([0x10, 1], Array(15).fill(0), [0])),
  segment(0xda, bytes([1, 1, 0, 0, 63, 0])),
  [0x3f, 0xff, 0xd9]
);
function jpeg({ exif, xmp, news } = {}) {
  const block = news && bytes("Photoshop 3.0\0", "8BIM", be16(0x0404), [0, 0], [0, 0], be16(news.length), news, news.length % 2 ? [0] : []);
  return bytes([0xff, 0xd8],
    exif ? segment(0xe1, bytes("Exif\0\0", exif)) : [],
    xmp ? segment(0xe1, bytes("http://ns.adobe.com/xap/1.0/\0", xmp)) : [],
    block ? segment(0xed, block) : [], DOT);
}
const xmp = (attributes, inner) => `<?xpacket begin="\ufeff" id="W5M0MpCehiHzreSzNTczkc9d"?><x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" ${attributes}>${inner}</rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end="w"?>`;

const photo = jpeg({
  exif: tiff(
    [[0x010f, 2, "Example"], [0x0110, 2, "Example One"], [0x0131, 2, "Example Camera 1.2"], [0x0132, 2, "2026:05:03 09:00:00"], [0x013b, 2, "Ada Example"]],
    [[0x9003, 2, "2026:05:01 13:20:30"], [0x9004, 2, "2026:05:01 13:20:30"], [0xa430, 2, "Борис Приклад"], [0xa431, 2, "EX-000123"], [0xa434, 2, "Example 35mm"]],
    [[1, 2, "N"], [2, 5, [[50, 1], [27, 1], [36, 100]]], [3, 2, "E"], [4, 5, [[30, 1], [31, 1], [2424, 100]]], [5, 1, [0]], [6, 5, [[1790, 10]]], [7, 5, [[10, 1], [20, 1], [31, 1]]], [17, 5, [[1235, 10]]], [29, 2, "2026:05:01"], [31, 5, [[9, 1]]]]
  ),
  xmp: xmp(`xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/" xmp:CreatorTool="Example Editor 5" xmp:ModifyDate="2026-05-03T09:00:00+03:00" photoshop:City="Kyiv" photoshop:Country="Ukraine"`,
    `<dc:creator xmlns:dc="http://purl.org/dc/elements/1.1/"><rdf:Seq><rdf:li>Ada Example</rdf:li></rdf:Seq></dc:creator><dc:subject xmlns:dc="http://purl.org/dc/elements/1.1/"><rdf:Bag><rdf:li>street</rdf:li><rdf:li>spring &amp; sun</rdf:li></rdf:Bag></dc:subject>`),
  news: iptc([80, "Ada Example"], [110, "Example Agency"], [120, "A street in spring"])
});

/** ZIP archive. */
function zip(files, pack = true) {
  const heads = [];
  const all = [];
  let at = 0;
  for (const [name, content] of files) {
    const raw = bytes(content);
    const packed = !pack || name === "mimetype" ? raw : deflateRawSync(raw);
    const n = bytes(name);
    const common = bytes(le16(0x0800), le16(packed === raw ? 0 : 8), le32(0x5a210000), le32(crc32(raw)), le32(packed.length), le32(raw.length), le16(n.length), le16(0));
    const local = bytes("PK\x03\x04", le16(20), common, n, packed);
    heads.push(bytes("PK\x01\x02", le16(20), le16(20), common, le16(0), le16(0), le16(0), le32(0), le32(at), n));
    all.push(local);
    at += local.length;
  }
  const list = bytes(...heads);
  return bytes(...all, list, "PK\x05\x06", le32(0), le16(heads.length), le16(heads.length), le32(list.length), le32(at), le16(0));
}
const X = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>';
const W = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"';
const core = `${X}<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>Звіт &amp; план</dc:title><dc:creator>Ada Example</dc:creator><cp:lastModifiedBy>Admin</cp:lastModifiedBy><cp:revision>4</cp:revision><cp:lastPrinted>2026-05-04T08:00:00Z</cp:lastPrinted><dcterms:created xsi:type="dcterms:W3CDTF">2026-05-02T07:00:00Z</dcterms:created><dcterms:modified xsi:type="dcterms:W3CDTF">2026-05-04T09:30:00Z</dcterms:modified></cp:coreProperties>`;
const app = `${X}<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Template>Normal.dotm</Template><TotalTime>42</TotalTime><Application>Example Writer</Application><AppVersion>16.0000</AppVersion><Company>Example Ltd</Company></Properties>`;
const types = `${X}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>`;
const inner = jpeg({ exif: tiff([[0x0110, 2, "Example Phone"]], [[0x9003, 2, "2026:03:01 10:00:00"], [0x9011, 2, "+02:00"]], [[1, 2, "S"], [2, 5, [[10, 1], [30, 1], [0, 1]]], [3, 2, "W"], [4, 5, [[20, 1], [0, 1], [0, 1]]]]) });
const word = zip([
  ["[Content_Types].xml", types],
  ["docProps/core.xml", core],
  ["docProps/app.xml", app],
  ["word/document.xml", `${X}<w:document ${W}><w:body><w:p><w:ins w:id="1" w:author="Boris Example" w:date="2026-05-03T10:00:00Z"><w:r><w:t>new</w:t></w:r></w:ins></w:p></w:body></w:document>`],
  ["word/comments.xml", `${X}<w:comments ${W}><w:comment w:id="0" w:author="Ada Example"/><w:comment w:id="1" w:author="Clara Example"/></w:comments>`],
  ["word/_rels/settings.xml.rels", `${X}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/attachedTemplate" Target="file:///\\\\files.example\\sales\\letter.dotx" TargetMode="External"/></Relationships>`],
  ["word/media/image1.jpeg", inner],
  ["word/media/image2.jpeg", jpeg()]
]);
const open = zip([
  ["mimetype", "application/vnd.oasis.opendocument.text"],
  ["META-INF/manifest.xml", `${X}<m/>`],
  ["meta.xml", `${X}<office:document-meta xmlns:office="o" xmlns:meta="m" xmlns:dc="d" xmlns:xlink="x"><office:meta><meta:initial-creator>Ada Example</meta:initial-creator><dc:creator>Clara Example</dc:creator><meta:creation-date>2026-05-01T10:00:00.123456789</meta:creation-date><dc:date>2026-05-02T11:00:00</dc:date><meta:generator>Example Office 7</meta:generator><meta:template xlink:href="/home/ada/letter.ott"/></office:meta></office:document-meta>`],
  ["content.xml", `${X}<office:document-content xmlns:office="o" xmlns:dc="d"><office:annotation><dc:creator>Boris Example</dc:creator></office:annotation></office:document-content>`]
], false);

/** PDF with its metadata in a compressed object stream. */
function pdf(info, { packed = false, protect = false } = {}) {
  const parts = [bytes("%PDF-1.7\n")];
  const add = (n, content) => parts.push(bytes(`${n} 0 obj\n`, content, "\nendobj\n"));
  const stream = (dict, data) => bytes(`<< ${dict} /Length ${data.length} >>\nstream\n`, data, "\nendstream");
  const about = bytes(xmp('xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmp:CreatorTool="Example Writer" xmp:CreateDate="2026-05-02T10:00:00+03:00"', ""));
  add(1, "<< /Type /Catalog /Pages 2 0 R /Metadata 4 0 R >>");
  add(2, "<< /Type /Pages /Kids [] /Count 0 >>");
  add(4, stream("/Type /Metadata /Subtype /XML", about));
  add(5, stream("/Type /XObject /Subtype /Image /Width 1 /Height 1 /Filter /DCTDecode", inner));
  if (packed) {
    const head = "3 0 ";
    add(6, stream(`/Type /ObjStm /N 1 /First ${head.length} /Filter /FlateDecode`, deflateSync(bytes(head, info))));
  } else add(3, info);
  parts.push(bytes(`trailer\n<< /Root 1 0 R /Info 3 0 R ${protect ? "/Encrypt 9 0 R " : ""}>>\n%%EOF\n`));
  return bytes(...parts);
}
const utf16 = (s) => `<FEFF${[...s].map((c) => c.charCodeAt(0).toString(16).padStart(4, "0")).join("")}>`;
const info = `<< /Title ${utf16("Звіт")} /Author (Ada \\(A.\\) Example) /Producer (Example PDF 3) /CreationDate (D:20260502100000+03'00') /Company (Example Ltd) >>`;

mkdirSync(folder, { recursive: true });
const files = {
  "photo.jpg": photo, "plain.jpg": jpeg(), "report.docx": word, "notes.odt": open,
  "paper.pdf": pdf(info), "packed.pdf": pdf(info, { packed: true }), "protected.pdf": pdf(info, { protect: true })
};
for (const [name, content] of Object.entries(files)) writeFileSync(path.join(folder, name), content);
console.log(Object.entries(files).map(([n, c]) => `${n}: ${c.length} bytes`).join("\n"));

// ---- Maltego graphs

const xml = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/"/g, "&quot;");
const MTG = 'xmlns:mtg="http://maltego.paterva.com/xml/mtgx"';
const props = (list) => list.map(([name, label, value, hidden = false]) =>
  `<mtg:Property displayName="${xml(label)}" hidden="${hidden}" name="${name}" nullable="true" readonly="false" type="string">${value === "" ? "<mtg:Value/>" : `<mtg:Value>${xml(value)}</mtg:Value>`}</mtg:Property>`).join("");
const node = (id, type, list, [x, y], { main = "", note = "" } = {}) =>
  `<node id="${id}"><data key="d4"><mtg:MaltegoEntity ${MTG} id="made-up-${id}" type="${type}"><mtg:Properties${main ? ` value="${main}"` : ""}>${props(list)}</mtg:Properties>${note ? `<mtg:Notes show="true"><![CDATA[${note}]]></mtg:Notes>` : ""}</mtg:MaltegoEntity></data><data key="d5"><mtg:EntityRenderer ${MTG}><mtg:Position x="${x}" y="${y}"/></mtg:EntityRenderer></data></node>`;
const edge = (id, from, to, type, list = []) =>
  `<edge id="${id}" source="${from}" target="${to}"><data key="d6"><mtg:MaltegoLink ${MTG} type="maltego.link.${type}"><mtg:Properties>${props(list)}</mtg:Properties></mtg:MaltegoLink></data></edge>`;
const graphml = (inside) => `<?xml version="1.0" encoding="UTF-8"?><graphml xmlns="http://graphml.graphdrawing.org/xmlns"><VersionInfo createdBy="Maltego" version="0"/><graph id="G" edgedefault="directed">${inside}</graph></graphml>`;
const drawn = graphml([
  // Edges may come before their nodes.
  edge("e0", "n0", "n1", "transform-link", [["maltego.link.transform.display-name", "Transform", "To IP Address [DNS]"], ["maltego.link.transform.run-date", "Date run", "2026-05-01 10:00:00.000 +0300"]]),
  node("n0", "maltego.Domain", [["fqdn", "Domain Name", "Example.com"], ["whois-info", "WHOIS Info", "Example Registrar & Co"], ["inner", "Inner", "not shown", true]], [0, 0], { note: "Where it began" }),
  node("n1", "maltego.IPv4Address", [["ipv4-address", "IP Address", "192.0.2.10"], ["ipaddress.internal", "Internal", "false"]], [200, 0]),
  node("n2", "maltego.Person", [["person.fullname", "Full Name", "Ada Example"], ["person.firstnames", "First Names", "Ada"]], [0, 200]),
  node("n3", "maltego.Person", [["person.fullname", "Full Name", "Ada Example"]], [200, 200]),
  node("n4", "maltego.Phrase", [["text", "Text", "Синій ліхтар"]], [400, 200]),
  node("n5", "maltego.DNSName", [["fqdn", "DNS Name", "198.51.100.7"]], [400, 0]),
  node("n6", "maltego.PhoneNumber", [["phonenumber", "Phone Number", "+1 202 555 0101 ext. 5"]], [600, 0]),
  node("n7", "maltego.Netblock", [["ipv4-range", "IP Range", "192.0.2.0-192.0.2.255"]], [600, 200]),
  node("n8", "maltego.affiliation.Twitter", [["person.name", "Name", "Ada Example"], ["affiliation.profile-url", "Profile URL", "https://social.example/ada"]], [0, 400], { main: "person.name" }),
  node("n9", "maltego.EmailAddress", [["email", "Email Address", "ada@example.org"]], [200, 400], { main: "email" }),
  node("n10", "maltego.Location", [["location.name", "Name", ""]], [400, 400]),
  node("n11", "example.BuiltWithTechnology", [["properties.technology", "Technology", "Example CMS"]], [600, 400]),
  edge("e1", "n2", "n0", "manual-link", [["maltego.link.manual.type", "Label", "owns"], ["maltego.link.manual.description", "Description", "Says so on the page"]]),
  edge("e2", "n3", "n4", "manual-link", [["maltego.link.manual.type", "Label", "said"]]),
  edge("e3", "n2", "n9", "manual-link"),
  edge("e4", "n0", "n10", "manual-link"),
  edge("e5", "n0", "n99", "manual-link")
].join(""));
const foreign = '<?xml version="1.0"?><graphml xmlns="http://graphml.graphdrawing.org/xmlns"><graph edgedefault="directed"><node id="a"/><node id="b"/><edge source="a" target="b"/></graph></graphml>';
const locked = zip([["Graphs/Graph1.graphml", drawn]]);
for (let i = 0; i < locked.length - 10; i++) {
  if (locked.readUInt32LE(i) === 0x04034b50) locked[i + 6] |= 1;
  if (locked.readUInt32LE(i) === 0x02014b50) locked[i + 8] |= 1;
}
const graphs = {
  "case.mtgx": zip([["version.properties", "maltego.client.version=0\n"], ["Graphs/Graph1.graphml", drawn], ["Entities/example.BuiltWithTechnology.entity", "<MaltegoEntity/>"]]),
  "case.graphml": bytes(drawn),
  "other.graphml": bytes(foreign),
  "newer.mtgl": zip([["version.properties", "maltego.client.version=0\n"], ["Graphs/Graph1/DataEntities/segments_1", "made up"]]),
  "locked.mtgx": locked
};
mkdirSync(path.join(folder, "..", "graphs"), { recursive: true });
for (const [name, content] of Object.entries(graphs)) writeFileSync(path.join(folder, "..", "graphs", name), content);
console.log(Object.entries(graphs).map(([n, c]) => `${n}: ${c.length} bytes`).join("\n"));
