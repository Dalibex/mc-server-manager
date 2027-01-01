import { expect, test, vi } from "vitest";
import { useErrorText } from "./errors";
import en from "./locales/en.json";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("vue-i18n", () => ({ useI18n: () => ({ t: (key: string) => key }) }));

test("every code with a text is explained", () => {
  const errorText = useErrorText();
  for (const code of Object.keys(en.errors)) expect(errorText(`code:${code}`)).toBe(`errors.${code}`);
});

test("another error is shown as it is", () => {
  const errorText = useErrorText();
  for (const text of ["code:strange", "code:toString", "No space left on device"]) {
    expect(errorText(text)).toBe(text);
  }
});
