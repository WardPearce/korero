import type { Config } from "../config";
import { watchParty } from "./social/watch";
import { whiteboard } from "./social/whiteboard";
import { backgammon } from "./games/backgammon/definition";
import { chess } from "./games/chess/definition";
import { ticTacToe } from "./games/tic-tac-toe/definition";
import { gameCapabilities, type AnyGameDefinition } from "./types";

/** Every game bundled with the server. Adding a game means adding its definition here. */
export const bundledGames: readonly AnyGameDefinition[] = [chess, ticTacToe, backgammon];

export function bundledActivities(settings: Config["activities"]): readonly AnyGameDefinition[] {
  return [...bundledGames, watchParty(settings), whiteboard(settings)];
}

/** The games one server offers, looked up by ID. */
export class GameRegistry {
  private readonly games = new Map<string, AnyGameDefinition>();

  constructor(definitions: readonly AnyGameDefinition[]) {
    for (const definition of definitions) this.register(definition);
  }

  register(definition: AnyGameDefinition) {
    if (!/^[a-z0-9-]{1,32}$/.test(definition.id)) throw new Error(`Invalid game ID ${definition.id}`);
    if (this.games.has(definition.id)) throw new Error(`Duplicate game ${definition.id}`);
    if (definition.minPlayers < 1 || definition.maxPlayers < definition.minPlayers) throw new Error(`Invalid player counts for ${definition.id}`);
    this.games.set(definition.id, definition);
  }

  get(id: string) { return this.games.get(id); }
  has(id: string) { return this.games.has(id); }
  list() { return [...this.games.values()]; }

  /** Only the listed IDs, in bundled order; an empty list keeps every game. Unknown IDs are a configuration error. */
  static select(definitions: readonly AnyGameDefinition[], ids: readonly string[]) {
    const unknown = ids.filter((id) => !definitions.some((definition) => definition.id === id));
    if (unknown.length) throw new Error(`Unknown game in activities.games: ${unknown.join(", ")}`);
    return new GameRegistry(ids.length ? definitions.filter(({ id }) => ids.includes(id)) : definitions);
  }
}

/** What clients need to list a game in the activity browser. */
export function describeGame(definition: AnyGameDefinition) {
  const { id, version, minPlayers, maxPlayers, metadata } = definition;
  return { id, version, minPlayers, maxPlayers, name: metadata.name, description: metadata.description, category: metadata.category,
    mode: metadata.mode, capabilities: definition.capabilities ?? gameCapabilities, spectators: metadata.spectators, settings: metadata.settings };
}
