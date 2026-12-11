(expected) => {
  if (location.origin !== "https://barbora.lv") throw Error("Open the supplied cart URL.");
  const cart = document.querySelector('[data-testid="cart-page-layout"]');
  if (!cart) throw Error("Wait for the cart page to load.");
  const links = [...cart.querySelectorAll('a[href^="/p/"]')];
  const items = expected.map(([id, url, requested]) => {
    const link = links.find(a => a.href === url);
    let actual = null;
    for (let row = link?.parentElement; row && row !== cart; row = row.parentElement) {
      if ([...row.querySelectorAll('a[href^="/p/"]')].some(a => a.href !== url)) break;
      const label = row.querySelector('[data-testid="cart-quantity-announcement"]');
      const match = label?.textContent.match(/(\d+(?:[.,]\d+)?)\s*[^\d]*$/);
      if (match) { actual = Number(match[1].replace(",", ".")); break; }
    }
    return { id, requested, actual };
  });
  return { verified: items.every(i => i.actual === i.requested), items,
    price_summary: cart.querySelector('[data-testid="price-summary"]')?.innerText ?? null };
}
