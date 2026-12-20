PRAGMA foreign_keys=OFF;--> statement-breakpoint
CREATE TABLE `__new_bans` (
	`account_id` text PRIMARY KEY NOT NULL,
	`actor_id` text,
	`expires_at` integer,
	FOREIGN KEY (`account_id`) REFERENCES `accounts`(`id`) ON UPDATE no action ON DELETE cascade,
	FOREIGN KEY (`actor_id`) REFERENCES `accounts`(`id`) ON UPDATE no action ON DELETE set null
);
--> statement-breakpoint
INSERT INTO `__new_bans`("account_id", "actor_id", "expires_at") SELECT "account_id", "actor_id", "expires_at" FROM `bans`;--> statement-breakpoint
DROP TABLE `bans`;--> statement-breakpoint
ALTER TABLE `__new_bans` RENAME TO `bans`;--> statement-breakpoint
PRAGMA foreign_keys=ON;--> statement-breakpoint
CREATE TABLE `__new_hearing_restrictions` (
	`account_id` text PRIMARY KEY NOT NULL,
	`actor_id` text,
	FOREIGN KEY (`account_id`) REFERENCES `accounts`(`id`) ON UPDATE no action ON DELETE cascade,
	FOREIGN KEY (`actor_id`) REFERENCES `accounts`(`id`) ON UPDATE no action ON DELETE set null
);
--> statement-breakpoint
INSERT INTO `__new_hearing_restrictions`("account_id", "actor_id") SELECT "account_id", "actor_id" FROM `hearing_restrictions`;--> statement-breakpoint
DROP TABLE `hearing_restrictions`;--> statement-breakpoint
ALTER TABLE `__new_hearing_restrictions` RENAME TO `hearing_restrictions`;--> statement-breakpoint
CREATE TABLE `__new_speaking_restrictions` (
	`account_id` text PRIMARY KEY NOT NULL,
	`actor_id` text,
	FOREIGN KEY (`account_id`) REFERENCES `accounts`(`id`) ON UPDATE no action ON DELETE cascade,
	FOREIGN KEY (`actor_id`) REFERENCES `accounts`(`id`) ON UPDATE no action ON DELETE set null
);
--> statement-breakpoint
INSERT INTO `__new_speaking_restrictions`("account_id", "actor_id") SELECT "account_id", "actor_id" FROM `speaking_restrictions`;--> statement-breakpoint
DROP TABLE `speaking_restrictions`;--> statement-breakpoint
ALTER TABLE `__new_speaking_restrictions` RENAME TO `speaking_restrictions`;--> statement-breakpoint
ALTER TABLE `accounts` ADD `deleted_at` integer;