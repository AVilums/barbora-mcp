async (id, target) => {
  if (location.origin !== "https://barbora.lv") throw Error("Open the supplied Barbora Latvia URL.");
  const card = () => document.querySelector(`[data-product-id="${id}"]`);
  const pause = ms => new Promise(resolve => setTimeout(resolve, ms));
  function state() {
    const root = card();
    const add = root?.querySelector('button[data-cnstrc-btn="add_to_cart"]');
    if (add) return { qty: 0, up: add };
    // The quantity is the labelled span between the decrement and increment buttons.
    for (const span of root?.querySelectorAll('span[aria-label]') ?? []) {
      const match = span.textContent.trim().match(/^(\d+(?:[.,]\d+)?)\s+/);
      const down = span.previousElementSibling, up = span.nextElementSibling;
      if (match && up?.tagName === "BUTTON" && down?.tagName === "BUTTON")
        return { qty: Number(match[1].replace(",", ".")), up, down };
    }
    throw Error("Product controls unavailable. Check the shop and retry.");
  }

  while (true) {
    const { qty, up, down } = state();
    if (qty === target) {
      // The shop debounces changes before persisting them.
      await pause(1500);
      if (state().qty !== target) throw Error("Barbora reverted the quantity.");
      return { id, displayed_quantity: target, verify_on_cart_page: true };
    }
    const button = qty < target ? up : down;
    if (!button || button.disabled) throw Error("The requested quantity cannot be set with these controls.");
    button.click();
    let next = qty;
    for (let tick = 0; tick < 50 && next === qty; tick++) {
      await pause(100);
      next = state().qty;
    }
    if (next === qty || (qty > 0 && (Math.abs(target - next) >= Math.abs(target - qty) || (target - qty) * (target - next) < 0)))
      throw Error("Quantity did not reach the requested step. Check for a shop prompt.");
  }
}
