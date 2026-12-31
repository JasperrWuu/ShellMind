import { invoke } from "@tauri-apps/api/core";
import { strFromU8, strToU8, unzipSync, zipSync } from "fflate";
export const structured = (name: string) => /\.(docx|xlsx|pdf)$/i.test(name);
const limit = 512000;
function xml(bytes: Uint8Array) {
  const source = strFromU8(bytes);
  if (/<!DOCTYPE|<!ENTITY/i.test(source)) throw Error("拒绝外部引用");
  const doc = new DOMParser().parseFromString(source, "application/xml");
  if (doc.querySelector("parsererror")) throw Error("文档结构无效");
  return doc;
}
const elements = (n: Document | Element, tag: string) =>
  Array.from(n.getElementsByTagNameNS("*", tag));
export function officeText(data: Uint8Array) {
  let budget = 16 * 1024 * 1024,
    files = 0;
  const zip = unzipSync(data, {
    filter: (entry) => {
      if (
        !/^(word\/document|xl\/sharedStrings|xl\/worksheets\/sheet\d+)\.xml$/.test(
          entry.name,
        )
      )
        return false;
      if (++files > 64 || (budget -= entry.originalSize) < 0)
        throw Error("超出文档展开上限");
      return true;
    },
  });
  const doc = zip["word/document.xml"];
  if (doc)
    return elements(xml(doc), "p")
      .map((p) =>
        elements(p, "t")
          .map((e) => e.textContent)
          .join(""),
      )
      .join("\n");
  const strings = zip["xl/sharedStrings.xml"]
    ? elements(xml(zip["xl/sharedStrings.xml"]), "si").map((s) => s.textContent)
    : [];
  return Object.keys(zip)
    .filter((s) => s.includes("worksheets/"))
    .map((path) => {
      const rows = elements(xml(zip[path]), "row").map((row) =>
        elements(row, "c")
          .map((cell) => {
            const v = elements(cell, "v")[0]?.textContent ?? "";
            const value =
              cell.getAttribute("t") === "s"
                ? strings[Number(v)]
                : (elements(cell, "t")[0]?.textContent ?? v);
            return (cell.getAttribute("r") || "") + "=" + value;
          })
          .join("\t"),
      );
      return [path, ...rows].join("\n");
    })
    .join("\n");
}
async function pdfText(bytes: Uint8Array) {
  const pdf = await import("pdfjs-dist");
  pdf.GlobalWorkerOptions.workerSrc = (
    await import("pdfjs-dist/build/pdf.worker.min.mjs?url")
  ).default;
  const task = pdf.getDocument({
    data: bytes,
    useWorkerFetch: false,
    disableFontFace: true,
    stopAtErrors: true,
  });
  const timer = setTimeout(() => void task.destroy(), 30000);
  try {
    const doc = await task.promise;
    let result = "";
    for (let i = 1; i <= doc.numPages; i++) {
      if (i > 300 || result.length > limit) return result + "\n…仅提取部分页面";
      const page = await doc.getPage(i);
      const content = await page.getTextContent();
      const text = content.items
        .map((item) =>
          "str" in item ? item.str + (item.hasEOL ? "\n" : " ") : "",
        )
        .join("")
        .trim();
      result +=
        "\n第 " + i + " 页\n" + (text || "[无可提取正文，需提供图片]") + "\n";
      page.cleanup();
    }
    return result;
  } finally {
    clearTimeout(timer);
    await task.destroy();
  }
}
export async function documentText(name: string, buffer: ArrayBuffer) {
  if (buffer.byteLength > 16 * 1024 * 1024) throw Error("文档超过 16 MiB");
  const bytes = new Uint8Array(buffer);
  const text = /\.pdf$/i.test(name) ? await pdfText(bytes) : officeText(bytes);
  if (!text.trim()) throw Error("文档无可读取正文");
  return text.length > limit
    ? text.slice(0, limit) + "\n…超出长度，仅部分提取"
    : text;
}
export async function lookupLibrary(
  root: string,
  query: string,
  file?: string,
  line = 0,
) {
  if (file && structured(file)) {
    const data = await invoke<ArrayBuffer>("library_document", { root, file });
    const lines = (await documentText(file, data)).split("\n");
    const body = lines.slice(line, line + 200).join("\n");
    return {
      line: line + 1,
      text: body.slice(0, 24000),
      more: lines.length > line + 200 || body.length > 24000,
      partial: false,
      hits: [],
    };
  }
  return invoke<{
    hits: { file: string; line?: number; match?: string }[];
    text: string;
    partial: boolean;
    more: boolean;
  }>("library", { root, query, file, line });
}
function escapeXml(s: string) {
  return s
    .replace(/[\x00-\x08\x0b\x0c\x0e-\x1f]/g, "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;");
}
export function officeReport(text: string, excel: boolean) {
  const main = excel ? "xl/workbook.xml" : "word/document.xml";
  const ns = "http://schemas.openxmlformats.org/";
  const rel = ns + "officeDocument/2006/relationships";
  const mime = "application/vnd.openxmlformats-officedocument.";
  const zip: Record<string, Uint8Array> = {};
  function put(file: string, xml: string) {
    zip[file] = strToU8('<?xml version="1.0" encoding="UTF-8"?>' + xml);
  }
  put(
    "_rels/.rels",
    '<Relationships xmlns="' +
      ns +
      'package/2006/relationships"><Relationship Id="rId1" Type="' +
      rel +
      '/officeDocument" Target="' +
      main +
      '"/></Relationships>',
  );
  put(
    "[Content_Types].xml",
    '<Types xmlns="' +
      ns +
      'package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/' +
      main +
      '" ContentType="' +
      mime +
      (excel ? "spreadsheetml.sheet" : "wordprocessingml.document") +
      '.main+xml"/>' +
      (excel
        ? '<Override PartName="/xl/worksheets/sheet1.xml" ContentType="' +
          mime +
          'spreadsheetml.worksheet+xml"/>'
        : "") +
      "</Types>",
  );
  const lines = escapeXml(text).split(/\r?\n/);
  if (excel) {
    const sheet = ns + "spreadsheetml/2006/main";
    put(
      main,
      '<workbook xmlns="' +
        sheet +
        '" xmlns:r="' +
        rel +
        '"><sheets><sheet name="报告" sheetId="1" r:id="rId1"/></sheets></workbook>',
    );
    put(
      "xl/_rels/workbook.xml.rels",
      '<Relationships xmlns="' +
        ns +
        'package/2006/relationships"><Relationship Id="rId1" Type="' +
        rel +
        '/worksheet" Target="worksheets/sheet1.xml"/></Relationships>',
    );
    put(
      "xl/worksheets/sheet1.xml",
      '<worksheet xmlns="' +
        sheet +
        '"><sheetData>' +
        lines
          .map(
            (s, i) =>
              '<row r="' +
              (i + 1) +
              '">' +
              s
                .split("\t")
                .map(
                  (cell) =>
                    '<c t="inlineStr"><is><t xml:space="preserve">' +
                    cell +
                    "</t></is></c>",
                )
                .join("") +
              "</row>",
          )
          .join("") +
        "</sheetData></worksheet>",
    );
  } else
    put(
      main,
      '<w:document xmlns:w="' +
        ns +
        'wordprocessingml/2006/main"><w:body>' +
        lines
          .map(
            (s) =>
              '<w:p><w:r><w:t xml:space="preserve">' + s + "</w:t></w:r></w:p>",
          )
          .join("") +
        "</w:body></w:document>",
    );
  return zipSync(zip);
}
export function saveReport(name: string, text: string) {
  const bytes = /\.(xlsx|docx)$/i.test(name)
    ? Array.from(officeReport(text, /\.xlsx$/i.test(name)))
    : undefined;
  return invoke<string | null>("export_file", {
    name,
    text: bytes ? "" : text,
    bytes,
  });
}
