import { describe, expect, it } from "vitest";
import { PERMISSIONS, sortPermissions, storeExtensionId } from "./extensions";

describe("extensions", () => {
  it("finds store extension ids", () => {
    const id = "ddkjiahejlhfcafbddmgiahcphecmpfh";
    expect(storeExtensionId(`https://chromewebstore.google.com/detail/ublock-origin-lite/${id}`)).toBe(id);
    expect(storeExtensionId(`https://chrome.google.com/webstore/detail/x/${id}`)).toBe(id);
    expect(storeExtensionId(`https://microsoftedge.microsoft.com/addons/detail/x/${id}`)).toBe(id);
    expect(storeExtensionId(`http://chromewebstore.google.com/detail/x/${id}`)).toBeNull();
    expect(storeExtensionId(`https://evil.example/detail/x/${id}`)).toBeNull();
    expect(storeExtensionId("https://chromewebstore.google.com/category/extensions")).toBeNull();
    expect(storeExtensionId("not a url")).toBeNull();
  });

  it("puts risky permissions first and names every group", () => {
    expect(sortPermissions(["storage", "allSites", "tabs"])[0]).toBe("allSites");
    for (const p of Object.values(PERMISSIONS)) expect(p.label.length).toBeGreaterThan(3);
  });
});
