// Bound initial rendering on large maps, without dropping paths after the first page.
export function depthGroup(label: string, ids: string[], color: string, path: (id: string) => string) {
  const section = document.createElement("section");
  const heading = document.createElement("h3");
  for (const text of [label, ids.length.toLocaleString()]) {
    const span = document.createElement("span");
    span.textContent = text;
    heading.append(span);
  }
  const more = document.createElement("button");
  more.className = "btn";
  section.append(heading, more);

  let offset = 0;
  function appendPage() {
    const page = document.createDocumentFragment();
    for (const id of ids.slice(offset, offset + 80)) {
      const row = document.createElement("button");
      row.className = "row";
      row.dataset.node = id;
      const dot = document.createElement("span");
      dot.className = "depth";
      dot.style.background = color;
      row.append(dot, path(id));
      page.append(row);
    }
    offset += page.childElementCount;
    const first = page.firstElementChild as HTMLButtonElement;
    more.before(page);
    if (offset === ids.length) more.remove();
    else more.textContent = `Show more (${(ids.length - offset).toLocaleString()} remaining)`;
    return first;
  }
  appendPage();
  more.onclick = () => appendPage().focus();
  return section;
}
