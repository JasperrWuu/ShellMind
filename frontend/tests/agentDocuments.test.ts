// @vitest-environment jsdom
import { it, expect } from "vitest";
import { officeReport, officeText } from "../src/agentDocuments";
it("round trips Office text and writes literal spreadsheet cells", () => {
  const text = "SW1 & SW2\n<上联> >\t=1+2";
  expect(officeText(officeReport(text, false))).toBe(text);
  expect(officeText(officeReport(text, true))).toContain("=<上联> >\t==1+2");
});
it("does not interpret malformed binary data as report text", () => {
  expect(() => officeText(new Uint8Array([1, 2, 3]))).toThrow();
});
