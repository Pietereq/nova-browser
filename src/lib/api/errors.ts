import type { AppError } from "../bindings/AppError";
import type { ErrorCode } from "../bindings/ErrorCode";

const CODES: readonly ErrorCode[] = ["validation", "notFound", "conflict", "blocked", "engine", "storage", "internal", "locked", "denied", "rateLimited"];

/** Error thrown by every API wrapper; `code` comes from the Rust side. */
export class ApiError extends Error {
  readonly code: ErrorCode;
  readonly field: string | null;
  constructor(e: AppError) {
    super(e.message);
    this.name = "ApiError";
    this.code = e.code;
    this.field = e.field;
  }
}

function isAppError(v: unknown): v is AppError {
  if (typeof v !== "object" || v === null) return false;
  const o = v as Record<string, unknown>;
  return (
    typeof o.message === "string" &&
    typeof o.code === "string" &&
    (CODES as readonly string[]).includes(o.code) &&
    (o.field === null || o.field === undefined || typeof o.field === "string")
  );
}

/** Normalises whatever `invoke` rejected with into an `ApiError`. */
export function toApiError(raw: unknown): ApiError {
  if (raw instanceof ApiError) return raw;
  if (isAppError(raw)) return new ApiError({ ...raw, field: raw.field ?? null });
  const message = typeof raw === "string" ? raw : raw instanceof Error ? raw.message : "Unknown error";
  return new ApiError({ code: "internal", message, field: null });
}
