import Foundation

public struct Work: Decodable, Equatable, Sendable {
    public var tasks: [Job]
    public var pulls, merged, issues: [ThreadItem]
    public var error: String?

    public struct Job: Decodable, Equatable, Sendable, Identifiable {
        public var key, title, state: String
        public var text, project, computer, link, folder, from: String?
        public var changed: Double?
        public var looked: Bool?
        public var question: Ask?
        public var result: Report?
        public var id: String { key }

        public struct Ask: Decodable, Equatable, Sendable {
            public var text: String
            public var options: [String]?
        }

        public struct Report: Decodable, Equatable, Sendable {
            public var summary: String
            public var decided, verified: String?
        }
    }

    public struct ThreadItem: Decodable, Equatable, Sendable, Identifiable {
        public var number: Int
        public var title, url: String
        public var status, repo, repository, checks: String?
        public var merged, updated: Double?
        public var draft: Bool?
        public var labels, blockedBy: [String]?
        public var id: String { url }
    }
}

public struct Review: Decodable, Sendable {
    public var url, head, state: String
    public var text, branch, base: String?
    public var files, added, removed: Int?
    public var checks: [Check]
    public struct Check: Decodable, Sendable {
        public var name, state: String
    }
}

extension Phone {
    public func watchWork(_ host: String) async throws {
        let data = try await request(host, "work.get", [:])
        work[host] = try JSONDecoder().decode(Work.self, from: data)
    }

    public func leaveWork(_ host: String) async {
        _ = try? await request(host, "work.leave", [:])
    }

    public func review(_ host: String, repository: String, number: Int) async throws -> Review {
        let data = try await request(host, "work.look", ["repository": repository, "number": number])
        return try JSONDecoder().decode(Review.self, from: data)
    }

    public func reply(_ host: String, task: Work.Job, text: String) async throws {
        let method = task.question == nil ? "work.change" : "work.answer"
        _ = try await request(host, method, ["task": task.key, "text": text])
    }

    public func approve(_ host: String, review: Review) async throws {
        _ = try await request(host, "work.approve", ["url": review.url, "head": review.head])
    }

    public func markRead(_ host: String, task: Work.Job) async throws {
        _ = try await request(host, "work.done", ["task": task.key])
    }
}
