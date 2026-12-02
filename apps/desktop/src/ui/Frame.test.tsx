import { afterEach, expect, test } from "vitest";
import { cleanup, render } from "@testing-library/react";
import { Frame, FrameCitation, FrameCitationSlot, useFrameCitationShown } from "./Frame";

afterEach(cleanup);

function Bar() {
  return <section className="bar" data-citation={useFrameCitationShown() || undefined}><FrameCitationSlot /></section>;
}

// The bar lays out from the Frame's record of the citation, not from whether
// its room is :empty, which some WebKit versions do not restyle when a portal
// fills it after the first render.
test("the bar knows the citation is drawn in its room, and when it leaves", () => {
  const view = (shown: boolean) => <Frame search={null} notice={null} bar={<Bar />}>
    {shown && <FrameCitation><span className="token">[@invented]</span></FrameCitation>}
  </Frame>;
  const { container, rerender } = render(view(false));
  const bar = () => container.querySelector(".bar")!;
  expect(bar().hasAttribute("data-citation")).toBe(false);
  rerender(view(true));
  expect(bar().hasAttribute("data-citation")).toBe(true);
  expect(bar().querySelector(".bar-citation .token")?.textContent).toBe("[@invented]");
  rerender(view(false));
  expect(bar().hasAttribute("data-citation")).toBe(false);
  expect(bar().querySelector(".bar-citation")?.childElementCount).toBe(0);
});

test("without a frame the citation is drawn in place and no bar claims it", () => {
  const { container } = render(<><Bar /><FrameCitation><span className="token">[@invented]</span></FrameCitation></>);
  expect(container.querySelector(".bar")?.hasAttribute("data-citation")).toBe(false);
  expect(container.querySelector(":scope > .token")?.textContent).toBe("[@invented]");
});
