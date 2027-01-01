import { expect, test } from "vitest";
import { dockerMemory, memoryText, parseMemory } from "./memory";

test("understands the usual ways to write an amount of memory", () => {
  const amounts = {
    "2048": 2048,
    "2048 MB": 2048,
    "2048m": 2048,
    "8G": 8192,
    " 8 gb ": 8192,
    "8 GiB": 8192,
    "8": 8192,
    "6,5 GB": 6656,
    "1.5g": 1536,
  };
  for (const [text, mb] of Object.entries(amounts)) expect(parseMemory(text), text).toBe(mb);
});

test("refuses what is not an amount", () => {
  for (const text of ["", "GB", "-4", "8 TB", "8 GB 2", "1e3", "ocho"]) {
    expect(parseMemory(text), text).toBeNull();
  }
});

test("writes an amount that it can read again", () => {
  expect(memoryText(8192)).toBe("8 GB");
  expect(memoryText(6000)).toBe("6000 MB");
  for (const mb of [1024, 1536, 6000, 131_072]) expect(parseMemory(memoryText(mb))).toBe(mb);
});

test("writes an amount for Docker, and none that Docker or Java would refuse", () => {
  const amounts = ["6 GB", "6", "6144 MB", "1,5 gb", "1000m", "4G"].map(dockerMemory);
  expect(amounts).toEqual(["6G", "6G", "6G", "1536M", "1000M", "4G"]);
  for (const text of ["", "lots", "50%", "0", "511 MB", "1025G"]) {
    expect(dockerMemory(text), text).toBeNull();
  }
});
