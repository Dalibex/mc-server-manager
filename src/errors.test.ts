import { expect, test, vi } from "vitest";
import { createI18n } from "vue-i18n";
import { useCreateErrorText } from "./errors";
import en from "./locales/en.json";
import es from "./locales/es.json";

const i18n = createI18n({ legacy: false, locale: "es", messages: { en, es } });
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("vue-i18n", async (load) => ({
  ...(await load<typeof import("vue-i18n")>()),
  useI18n: () => i18n.global,
}));

test("every reason to refuse a new server has its text in both languages", () => {
  for (const locale of ["es", "en"] as const) {
    i18n.global.locale.value = locale;
    const textOf = useCreateErrorText();
    const { nameProblem, error } = { es, en }[locale].newServer;
    for (const detail of Object.keys(nameProblem)) {
      expect(textOf({ code: "name", detail }), detail).not.toContain("newServer.");
    }
    for (const code of Object.keys(error)) {
      expect(textOf({ code }), code).not.toContain("newServer.");
    }
  }
});

test("shows the letters that a name cannot have, and the details of the system", () => {
  i18n.global.locale.value = "es";
  const textOf = useCreateErrorText();
  expect(textOf({ code: "name", detail: "letters" })).toContain('/ \\ : * ? " < > |');
  expect(textOf({ code: "noAnswer", detail: "timeout: connect" })).toMatch(/\(timeout: connect\)$/);
  expect(textOf({ code: "other", detail: "code:closing" })).toBe(es.errors.closing);
  expect(textOf("code:busy")).toBe(es.errors.busy);
});
