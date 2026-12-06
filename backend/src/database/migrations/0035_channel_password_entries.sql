CREATE TABLE `channel_password_entries` (
	`account_id` text NOT NULL,
	`channel_id` text NOT NULL,
	`password_hash` text NOT NULL,
	PRIMARY KEY(`account_id`, `channel_id`),
	FOREIGN KEY (`account_id`) REFERENCES `accounts`(`id`) ON UPDATE no action ON DELETE cascade,
	FOREIGN KEY (`channel_id`) REFERENCES `channels`(`id`) ON UPDATE no action ON DELETE cascade
);
--> statement-breakpoint
CREATE INDEX `channel_password_entries_channel` ON `channel_password_entries` (`channel_id`);