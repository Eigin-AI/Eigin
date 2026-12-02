import { error, fail } from "@sveltejs/kit";
import { requireReviewCall } from "#lib/server/review-access.ts";
import { messages, origin, publishedCalls } from "#lib/server/runtime.ts";
import { boundedForm } from "#lib/server/form.ts";
import type { Actions, PageServerLoad, RequestEvent } from "./$types";

export const load: PageServerLoad = async ({ locals, params }) => {
  const { user, call } = await requireReviewCall(locals.user, params.slug);
  const service = messages();
  return {
    ...(await service.list(user, call.slug)),
    audience: await service.audience(user, call.slug),
    configured: service.configured,
    resultsUrl: (await publishedCalls().result(call.slug))
      ? `${origin()}/calls/${call.slug}`
      : null,
  };
};
async function run(event: RequestEvent, operation: string) {
  const { user, call } = await requireReviewCall(
    event.locals.user,
    event.params.slug,
  );
  if (event.request.headers.get("origin") !== origin())
    error(403, "Invalid request origin.");
  const fields = await boundedForm(event.request, 65536);
  const id = String(fields.get("id") ?? "");
  const service = messages();
  try {
    if (operation === "prepare") {
      await service.create(
        user,
        call.slug,
        String(fields.get("subject") ?? ""),
        String(fields.get("markdown") ?? ""),
        fields.getAll("excluded").map(String),
      );
    } else {
      if (!/^[\da-f-]{36}$/i.test(id))
        return fail(400, { message: "Invalid message." });
      if (operation === "edit") await service.edit(user, call.slug, id);
      if (operation === "test")
        await service.test(
          user,
          call.slug,
          id,
          String(fields.get("address") ?? "").trim(),
        );
      if (operation === "confirm")
        await service.confirm(
          user,
          call.slug,
          id,
          fields.get("acknowledged") === "on",
        );
      if (operation === "next" || operation === "retry")
        return {
          more: await service.next(
            user,
            call.slug,
            id,
            operation === "retry",
          ),
        };
    }
    return {
      message:
        operation === "test"
          ? "Test accepted by Scaleway. Check your inbox before confirming."
          : "Saved.",
    };
  } catch (e) {
    // Provider errors never include recipient addresses or secrets in responses.
    return fail(400, {
      message:
        e instanceof Error && !("code" in e)
          ? e.message
          : "The operation could not be completed. Reload to check progress before trying again.",
    });
  }
}
export const actions: Actions = {
  edit: (event) => run(event, "edit"),
  prepare: (event) => run(event, "prepare"),
  test: (event) => run(event, "test"),
  confirm: (event) => run(event, "confirm"),
  next: (event) => run(event, "next"),
  retry: (event) => run(event, "retry"),
};
