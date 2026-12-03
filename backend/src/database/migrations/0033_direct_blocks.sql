CREATE TABLE `direct_blocks` (
	`owner_id` text NOT NULL,
	`blocked_id` text NOT NULL,
	PRIMARY KEY(`owner_id`, `blocked_id`),
	FOREIGN KEY (`owner_id`) REFERENCES `accounts`(`id`) ON UPDATE no action ON DELETE cascade,
	FOREIGN KEY (`blocked_id`) REFERENCES `accounts`(`id`) ON UPDATE no action ON DELETE cascade,
	CONSTRAINT "direct_block_participants" CHECK("direct_blocks"."owner_id" != "direct_blocks"."blocked_id")
);
