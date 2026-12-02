/** A photo, video or looping GIF attached to a post. Every URL is `https`. */
export type LinkPreviewMedia = {
  type: "image" | "video" | "gif";
  url: string;
  thumbnail: string | null;
  width: number | null;
  height: number | null;
};

/** An X post, read from the configured FxTwitter-compatible API. */
export type LinkPreviewPost = {
  url: string;
  authorName: string;
  authorHandle: string;
  authorAvatar: string | null;
  /** Plain text with line breaks kept. */
  text: string;
  publishedAt: string | null;
  replies: number | null;
  reposts: number | null;
  likes: number | null;
  media: LinkPreviewMedia[];
  /** The post this one quotes; quotes are not nested further. */
  quote: LinkPreviewPost | null;
};

/**
 * What a client needs to draw a link card. `kind` is `image` or `video` when the URL serves that media directly,
 * and `post` when `post` describes an X post. Posts also fill `title`, `description` and `image`, so a client that
 * only knows page cards can still show one.
 */
export type LinkPreview = {
  url: string;
  kind: "page" | "image" | "video" | "post";
  title: string | null;
  description: string | null;
  siteName: string | null;
  image: string | null;
  themeColor: string | null;
  /** The page asks for its image to be shown wide, as `twitter:card = summary_large_image` does. */
  largeImage: boolean;
  author: string | null;
  /** ISO 8601. */
  publishedAt: string | null;
  /** The site's `https` icon. */
  icon: string | null;
  /** An `https` MP4 or WebM file the page names as its video. */
  video: string | null;
  post: LinkPreviewPost | null;
};
