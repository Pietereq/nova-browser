import { describe, expect, it } from "vitest";
import { ApiError, toApiError } from "./errors";

describe("toApiError", () => {
  it("keeps a well-formed AppError", () => {
    const e = toApiError({ code: "validation", message: "Name is too long", field: "name" });
    expect(e).toBeInstanceOf(ApiError);
    expect(e.code).toBe("validation");
    expect(e.field).toBe("name");
    expect(e.message).toBe("Name is too long");
  });

  it("treats a missing field as null", () => {
    expect(toApiError({ code: "notFound", message: "x" }).field).toBeNull();
  });

  it("maps unknown codes and plain strings to internal", () => {
    expect(toApiError({ code: "nope", message: "x" }).code).toBe("internal");
    const s = toApiError("command view_foo not found");
    expect(s.code).toBe("internal");
    expect(s.message).toBe("command view_foo not found");
  });

  it("maps Error objects and garbage", () => {
    expect(toApiError(new Error("boom")).message).toBe("boom");
    expect(toApiError(42).message).toBe("Unknown error");
    expect(toApiError(null).code).toBe("internal");
  });

  it("is idempotent", () => {
    const e = toApiError({ code: "engine", message: "down", field: null });
    expect(toApiError(e)).toBe(e);
  });
});
