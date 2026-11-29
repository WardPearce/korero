CREATE TABLE `custom_emojis` (
	`id` text PRIMARY KEY NOT NULL,
	`kind` text NOT NULL,
	`name` text NOT NULL,
	`mime` text NOT NULL,
	`size` integer NOT NULL,
	`width` integer NOT NULL,
	`height` integer NOT NULL,
	`animated` integer NOT NULL,
	`data` blob NOT NULL,
	`created_by` text,
	`created_at` integer NOT NULL,
	FOREIGN KEY (`created_by`) REFERENCES `accounts`(`id`) ON UPDATE no action ON DELETE set null
);
--> statement-breakpoint
CREATE UNIQUE INDEX `custom_emojis_name` ON `custom_emojis` (`kind`,`name`);--> statement-breakpoint
ALTER TABLE `messages` ADD `sticker_id` text;--> statement-breakpoint
INSERT OR IGNORE INTO `permissions`(`name`) VALUES ('manageEmojis');--> statement-breakpoint
INSERT OR IGNORE INTO `role_permissions`(`role`, `permission`) SELECT `name`, 'manageEmojis' FROM `roles` WHERE `name` IN ('Administrator', 'Owner');
