CREATE TABLE `direct_attachments` (
	`message_id` text NOT NULL,
	`position` integer NOT NULL,
	`sender_id` text NOT NULL,
	`recipient_id` text NOT NULL,
	`created_at` integer NOT NULL,
	`size` integer NOT NULL,
	`data` blob NOT NULL,
	PRIMARY KEY(`message_id`, `position`),
	FOREIGN KEY (`sender_id`) REFERENCES `accounts`(`id`) ON UPDATE no action ON DELETE no action,
	FOREIGN KEY (`recipient_id`) REFERENCES `accounts`(`id`) ON UPDATE no action ON DELETE no action
);
--> statement-breakpoint
CREATE INDEX `direct_attachments_sender` ON `direct_attachments` (`sender_id`);--> statement-breakpoint
CREATE INDEX `direct_attachments_retention` ON `direct_attachments` (`created_at`);