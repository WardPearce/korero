import { socialCapabilities, type GameDefinition } from "../types";
import { boardView, createBoard, drawingAction, drawingPresence, drawingSettings, editBoard, readBoard, type DrawingBoard, type DrawingLimits } from "./drawing";

export function whiteboard(limits: DrawingLimits & { social_participants: number }):
    GameDefinition<DrawingBoard, ReturnType<typeof drawingAction>, ReturnType<typeof boardView>, ReturnType<typeof drawingSettings>> {
  return {
    id: "whiteboard", version: 1, minPlayers: 1, maxPlayers: limits.social_participants,
    metadata: { name: "Whiteboard", description: "Draw together on a shared canvas", category: "creative", mode: "realTime", spectators: true, settings: [] },
    capabilities: { ...socialCapabilities, concurrency: "merge" },
    validateSettings: drawingSettings,
    validateAction: drawingAction,
    validateSignal: drawingPresence,
    create: createBoard,
    onAction: (board, action, player, context, access) => editBoard(board, action, player.accountId, access?.administer ?? false, context, limits),
    getView: (board) => boardView(board, limits),
    readData: readBoard,
    getResult: () => null,
  };
}
