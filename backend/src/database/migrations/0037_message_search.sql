-- Substring search over message text. An external-content FTS5 table keyed by `messages.rowid` stores only the trigram
-- index; the text itself stays in `messages`. `detail=full` is required for phrase queries, which give exact substring
-- matching. `columnsize=0` drops the per-row sizes that only relevance ranking uses; search orders by `rowid` instead.
-- The trigram tokenizer folds case and keeps diacritics, so `école` matches `ÉCOLE` but not `ecole`.
CREATE VIRTUAL TABLE `message_search` USING fts5(`text`, content='messages', content_rowid='rowid', tokenize='trigram',
  columnsize=0);
--> statement-breakpoint
-- Like `PRAGMA secure_delete`, remove a deleted or edited message's text from the index immediately instead of
-- leaving it in older index segments until they merge.
INSERT INTO `message_search` (`message_search`, `rank`) VALUES ('secure-delete', 1);
--> statement-breakpoint
-- Triggers keep the index in step with every write path, including foreign-key cascades and retention pruning.
CREATE TRIGGER `message_search_insert` AFTER INSERT ON `messages` BEGIN
  INSERT INTO `message_search` (`rowid`, `text`) VALUES (NEW.`rowid`, NEW.`text`);
END;
--> statement-breakpoint
CREATE TRIGGER `message_search_delete` AFTER DELETE ON `messages` BEGIN
  INSERT INTO `message_search` (`message_search`, `rowid`, `text`) VALUES ('delete', OLD.`rowid`, OLD.`text`);
END;
--> statement-breakpoint
CREATE TRIGGER `message_search_update` AFTER UPDATE OF `text` ON `messages` BEGIN
  INSERT INTO `message_search` (`message_search`, `rowid`, `text`) VALUES ('delete', OLD.`rowid`, OLD.`text`);
  INSERT INTO `message_search` (`rowid`, `text`) VALUES (NEW.`rowid`, NEW.`text`);
END;
--> statement-breakpoint
-- Index existing messages. Migrations run in one transaction, so a failure leaves no partial index.
INSERT INTO `message_search` (`message_search`) VALUES ('rebuild');
