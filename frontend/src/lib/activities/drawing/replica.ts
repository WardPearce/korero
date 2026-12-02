import { applyBoardDelta, type BoardDelta, type BoardPage, type DrawingObject } from "korero-chat/source";

export class DrawingReplica {
  revision = -1;
  objects = new Map<string, DrawingObject>();

  receive(revision: number, updates: readonly BoardDelta[]) {
    for (const delta of updates) {
      if (delta.to <= this.revision) continue;
      const next = applyBoardDelta(this.objects, this.revision, delta);
      if (!next) break;
      this.objects = next;
      this.revision = delta.to;
    }
    return this.revision >= revision;
  }

  async recover(read: (offset: number, revision?: number) => Promise<BoardPage>, active: () => boolean) {
    const first = await read(0);
    const objects = new Map(first.objects.map((object) => [object.id, object]));
    let offset = first.next;
    while (offset !== null && active()) {
      const page = await read(offset, first.revision);
      if (page.revision !== first.revision || (page.next !== null && page.next <= offset)) throw new Error("Invalid drawing page");
      for (const object of page.objects) objects.set(object.id, object);
      offset = page.next;
    }
    if (active() && first.revision >= this.revision) {
      this.objects = objects;
      this.revision = first.revision;
    }
  }
}
