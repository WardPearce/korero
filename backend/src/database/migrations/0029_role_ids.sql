-- Roles are keyed by a UUID so their names can change. Built-in roles take fixed IDs; custom roles get random v4 UUIDs.
-- The migrator runs inside a transaction, where `PRAGMA foreign_keys` cannot change, so the new tables reference
-- `__new_roles` and pick up the final name when it is renamed.
CREATE TEMP TABLE `role_ids` (`name` text PRIMARY KEY NOT NULL, `id` text NOT NULL, `step` integer NOT NULL);
--> statement-breakpoint
INSERT INTO `role_ids` (`name`, `id`, `step`)
SELECT `name`, CASE `name`
    WHEN 'Guest' THEN '00000000-0000-4000-8000-000000000100'
    WHEN 'Member' THEN '00000000-0000-4000-8000-000000000101'
    WHEN 'Moderator' THEN '00000000-0000-4000-8000-000000000102'
    WHEN 'Administrator' THEN '00000000-0000-4000-8000-000000000103'
    WHEN 'Owner' THEN '00000000-0000-4000-8000-000000000104'
    ELSE lower(hex(randomblob(4))) || '-' || lower(hex(randomblob(2))) || '-4' || substr(lower(hex(randomblob(2))), 2) || '-' ||
      substr('89ab', 1 + abs(random() % 4), 1) || substr(lower(hex(randomblob(2))), 2) || '-' || lower(hex(randomblob(6)))
  END, row_number() OVER (ORDER BY `name`)
FROM `roles`;
--> statement-breakpoint
CREATE TABLE `__new_roles` (
	`id` text PRIMARY KEY NOT NULL,
	`name` text NOT NULL,
	`rank` integer NOT NULL,
	`mentionable` integer DEFAULT false NOT NULL
);
--> statement-breakpoint
INSERT INTO `__new_roles` (`id`, `name`, `rank`, `mentionable`)
SELECT `role_ids`.`id`, `roles`.`name`, `roles`.`rank`, `roles`.`mentionable` FROM `roles` JOIN `role_ids` ON `role_ids`.`name` = `roles`.`name`;
--> statement-breakpoint
CREATE TABLE `__new_account_roles` (
	`account_id` text NOT NULL,
	`role` text NOT NULL,
	PRIMARY KEY(`account_id`, `role`),
	FOREIGN KEY (`account_id`) REFERENCES `accounts`(`id`) ON UPDATE no action ON DELETE cascade,
	FOREIGN KEY (`role`) REFERENCES `__new_roles`(`id`) ON UPDATE no action ON DELETE no action
);
--> statement-breakpoint
INSERT INTO `__new_account_roles` (`account_id`, `role`)
SELECT `account_id`, `role_ids`.`id` FROM `account_roles` JOIN `role_ids` ON `role_ids`.`name` = `account_roles`.`role`;
--> statement-breakpoint
CREATE TABLE `__new_channel_overrides` (
	`channel_id` text NOT NULL,
	`role` text NOT NULL,
	`permission` text NOT NULL,
	`allow` integer NOT NULL,
	PRIMARY KEY(`channel_id`, `role`, `permission`),
	FOREIGN KEY (`channel_id`) REFERENCES `channels`(`id`) ON UPDATE no action ON DELETE cascade,
	FOREIGN KEY (`role`) REFERENCES `__new_roles`(`id`) ON UPDATE no action ON DELETE no action,
	FOREIGN KEY (`permission`) REFERENCES `permissions`(`name`) ON UPDATE no action ON DELETE no action,
	CONSTRAINT "override_allow" CHECK("__new_channel_overrides"."allow" IN (0,1))
);
--> statement-breakpoint
INSERT INTO `__new_channel_overrides` (`channel_id`, `role`, `permission`, `allow`)
SELECT `channel_id`, `role_ids`.`id`, `permission`, `allow` FROM `channel_overrides` JOIN `role_ids` ON `role_ids`.`name` = `channel_overrides`.`role`;
--> statement-breakpoint
CREATE TABLE `__new_role_permissions` (
	`role` text NOT NULL,
	`permission` text NOT NULL,
	PRIMARY KEY(`role`, `permission`),
	FOREIGN KEY (`role`) REFERENCES `__new_roles`(`id`) ON UPDATE no action ON DELETE no action,
	FOREIGN KEY (`permission`) REFERENCES `permissions`(`name`) ON UPDATE no action ON DELETE no action
);
--> statement-breakpoint
INSERT INTO `__new_role_permissions` (`role`, `permission`)
SELECT `role_ids`.`id`, `permission` FROM `role_permissions` JOIN `role_ids` ON `role_ids`.`name` = `role_permissions`.`role`;
--> statement-breakpoint
DROP TABLE `account_roles`;--> statement-breakpoint
DROP TABLE `channel_overrides`;--> statement-breakpoint
DROP TABLE `role_permissions`;--> statement-breakpoint
DROP TABLE `roles`;--> statement-breakpoint
ALTER TABLE `__new_roles` RENAME TO `roles`;--> statement-breakpoint
ALTER TABLE `__new_account_roles` RENAME TO `account_roles`;--> statement-breakpoint
ALTER TABLE `__new_channel_overrides` RENAME TO `channel_overrides`;--> statement-breakpoint
ALTER TABLE `__new_role_permissions` RENAME TO `role_permissions`;--> statement-breakpoint
CREATE INDEX `account_roles_role` ON `account_roles` (`role`);--> statement-breakpoint
CREATE UNIQUE INDEX `roles_rank_unique` ON `roles` (`rank`);--> statement-breakpoint
-- Fails if two existing roles differ only in case; role creation has always rejected that.
CREATE UNIQUE INDEX `roles_name_unique` ON `roles` (lower(`name`));--> statement-breakpoint
UPDATE `settings` SET `value` = (SELECT `id` FROM `role_ids` WHERE `role_ids`.`name` = `settings`.`value`)
WHERE `key` = 'defaultRole' AND `value` IN (SELECT `name` FROM `role_ids`);
--> statement-breakpoint
UPDATE `message_mentions` SET `target` = (SELECT `id` FROM `role_ids` WHERE `role_ids`.`name` = `message_mentions`.`target`)
WHERE `kind` = 'role' AND `target` IN (SELECT `name` FROM `role_ids`);
--> statement-breakpoint
-- Stored mention pills keep the attribute text the client serialised. Browsers escape `&`, `"` and no-break spaces in
-- attribute values, and newer ones also escape `<` and `>`, so each escaped spelling and the raw name are rewritten,
-- one role per recursion step.
WITH RECURSIVE `rewritten` (`id`, `step`, `html`) AS (
  SELECT `id`, 0, `html` FROM `messages` WHERE `html` LIKE '%data-mention="role:%'
  UNION ALL
  SELECT `rewritten`.`id`, `rewritten`.`step` + 1,
    replace(replace(replace(`rewritten`.`html`,
      'data-mention="role:' || replace(replace(`spelled`.`attribute`, '<', '&lt;'), '>', '&gt;') || '"', 'data-mention="role:' || `spelled`.`role_id` || '"'),
      'data-mention="role:' || `spelled`.`attribute` || '"', 'data-mention="role:' || `spelled`.`role_id` || '"'),
      'data-mention="role:' || `spelled`.`name` || '"', 'data-mention="role:' || `spelled`.`role_id` || '"')
  FROM `rewritten` JOIN (
    SELECT `step`, `name`, `id` AS `role_id`,
      replace(replace(replace(`name`, '&', '&amp;'), '"', '&quot;'), char(160), '&nbsp;') AS `attribute` FROM `role_ids`
  ) AS `spelled` ON `spelled`.`step` = `rewritten`.`step` + 1
)
UPDATE `messages` SET `html` = (SELECT `html` FROM `rewritten` WHERE `rewritten`.`id` = `messages`.`id`
  ORDER BY `step` DESC LIMIT 1)
WHERE `id` IN (SELECT `id` FROM `rewritten`);
--> statement-breakpoint
DROP TABLE `role_ids`;
