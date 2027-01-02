import ShellrunnerKit
import SwiftUI

struct WorkView: View {
    let preferred: String?
    var person: Companion?
    @Environment(Phone.self) private var phone
    @State private var selected: String?
    @State private var page = Page.tasks
    @State private var problem: String?
    @State private var job: Work.Job?
    @State private var pull: Work.ThreadItem?
    @State private var since: Double?

    private enum Page: String, CaseIterable { case tasks = "Tasks", pulls = "Pull requests", issues = "Issues" }
    private var hosts: [Computer] { phone.computers.filter { $0.online && $0.snapshot?.phoneWork == true } }
    private var computer: Computer? {
        let match = hosts.first { $0.id == (selected ?? preferred) }
        return person == nil ? match ?? hosts.first : match
    }

    var body: some View {
        if let computer {
            let id = computer.id
            let key = "visited.\(id)"
            VStack(spacing: 0) {
                if person == nil {
                    HStack {
                        Text("Work from").foregroundStyle(Theme.muted)
                        Spacer()
                        Menu {
                            ForEach(hosts) { host in
                                Button(host.name) { selected = host.id }
                            }
                        } label: {
                            Label(computer.name, systemImage: "desktopcomputer").frame(minHeight: 44)
                        }.disabled(hosts.count < 2)
                    }.padding(.horizontal)
                }
                if person == nil || person?.repo != nil {
                    HStack(spacing: 0) {
                        ForEach(Page.allCases, id: \.self) { item in
                            Button { page = item } label: {
                                Text(item.rawValue).font(.subheadline.weight(.medium))
                                    .frame(maxWidth: .infinity, minHeight: 44)
                                    .foregroundStyle(page == item ? Theme.brand : Theme.muted)
                                    .overlay(alignment: .bottom) {
                                        if page == item { Rectangle().fill(Theme.brand).frame(height: 2) }
                                    }
                                    .contentShape(Rectangle())
                            }.accessibilityAddTraits(page == item ? .isSelected : [])
                        }
                    }
                }
                Hairline()
                ScrollView {
                    if let problem { Notice(text: problem) }
                    else if let work = phone.work[id] {
                        content(work, host: computer)
                    } else { ProgressView().padding() }
                }
            }
            .id(id)
            .task(id: id) {
                problem = nil
                let defaults = UserDefaults.standard
                let last = defaults.double(forKey: key)
                let now = Date().timeIntervalSince1970
                if person == nil && (last == 0 || now - last > 1800) {
                    defaults.set(last == 0 ? now : last, forKey: key + ".left")
                }
                since = defaults.object(forKey: key + ".left") as? Double
                do { try await phone.watchWork(id) }
                catch { if !Task.isCancelled { problem = error.localizedDescription } }
            }
            .onDisappear {
                if person == nil && phone.work[id] != nil {
                    UserDefaults.standard.set(Date().timeIntervalSince1970, forKey: key)
                }
                Task { await phone.leaveWork(id) }
            }
            .sheet(item: $job) { job in
                WorkDetail(host: id, job: job)
            }
            .sheet(item: $pull) { item in
                WorkDetail(host: id, item: item)
            }
        } else {
            Notice(text: "Computer offline")
        }
    }

    private func content(_ work: Work, host: Computer) -> some View {
        let jobs = work.tasks.filter { task in
            guard let person else { return true }
            return task.belongs(to: person)
        }.sorted { ($0.changed ?? 0) > ($1.changed ?? 0) }
        let items = (page == .issues ? work.issues : work.pulls + work.merged).filter { item in
            guard let repo = person?.repo else { return true }
            return (item.repo ?? item.repository)?.lowercased() == repo.lowercased()
        }
        return LazyVStack(alignment: .leading, spacing: 0) {
            if page == .tasks {
                let latest = jobs.filter { ($0.changed ?? 0) > (since ?? .infinity) && $0.status != "Running" }
                let keys = Set(latest.map(\.key))
                if !latest.isEmpty {
                    SectionLabel("Since last visit")
                    ForEach(latest) { taskRow($0, host.name) }
                    if latest.count < jobs.count { SectionLabel("Earlier") }
                }
                ForEach(jobs.filter { !keys.contains($0.key) }) { taskRow($0, host.name) }
                if jobs.isEmpty { empty("No tasks yet") }
            } else {
                if let error = work.error { Notice(text: error) }
                ForEach(items) { item in
                    Button { pull = item } label: {
                        row(item.title, [item.repo ?? item.repository ?? "", "#\(item.number)"],
                            item.label)
                    }.buttonStyle(.plain)
                    Hairline()
                }
                if items.isEmpty && work.error == nil { empty(page == .issues ? "No open issues" : "No pull requests") }
            }
        }
    }

    private func empty(_ message: String) -> some View {
        Text(message).foregroundStyle(Theme.muted).padding()
    }

    private func taskRow(_ job: Work.Job, _ name: String) -> some View {
        VStack(spacing: 0) {
            Button { self.job = job } label: {
                row(job.title, [job.project ?? "", job.computer ?? name], job.status)
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("job-\(job.key)")
            Hairline()
        }
    }

    private func row(_ title: String, _ details: [String], _ status: String) -> some View {
        HStack {
            VStack(alignment: .leading, spacing: 5) {
                Text(title).font(.headline)
                Text(details.filter { !$0.isEmpty }.joined(separator: " / ")).font(.footnote).foregroundStyle(Theme.muted)
                Text(status).font(.footnote).foregroundStyle(Theme.brand)
            }
            Spacer()
            Image(systemName: "chevron.right").foregroundStyle(Theme.muted)
        }.padding().contentShape(Rectangle())
    }
}

private struct WorkDetail: View {
    let host: String
    var job: Work.Job?
    var item: Work.ThreadItem?
    @Environment(Phone.self) private var phone
    @Environment(\.dismiss) private var dismiss
    @State private var reply = ""
    @State private var problem: String?
    @State private var sending = false
    @State private var review: Review?
    @State private var confirming = false

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    Text(job?.title ?? item?.title ?? "").font(.title2.bold())
                    if let item {
                        Text([item.repository ?? item.repo, "#\(item.number)", item.checks].compactMap { $0 }.joined(separator: "  "))
                        if let labels = item.labels { Text(labels.joined(separator: ", ")).foregroundStyle(Theme.muted) }
                        if let blockers = item.blockedBy, !blockers.isEmpty { Text("Blocked by " + blockers.joined(separator: ", ")) }
                        if let review {
                            Text(review.text ?? "")
                            Text("\(review.files ?? 0) files  +\(review.added ?? 0)  −\(review.removed ?? 0)")
                            Text(String(review.head.prefix(8))).font(Theme.mono)
                            ForEach(review.checks.indices, id: \.self) { index in
                                let check = review.checks[index]
                                Text("\(check.name) / \(check.state)")
                            }
                            if review.state == "OPEN", review.url == item.url {
                                Button("Looks good") { confirming = true }
                                    .buttonStyle(.shell(.primary)).disabled(sending)
                                    .confirmationDialog("Mark ready and allow automatic merge if available?", isPresented: $confirming, titleVisibility: .visible) {
                                        Button("Approve this revision") { perform { try await phone.approve(host, review: review) } }
                                    }
                            }
                        }
                    }
                    if let job { taskDetails(job) }
                    if let address = job?.link ?? item?.url, let url = URL(string: address), url.scheme == "https" {
                        Link("Open on GitHub", destination: url).frame(minHeight: 44)
                    }
                    if let problem { Notice(text: problem) }
                }
                .frame(maxWidth: .infinity, alignment: .leading).padding()
            }
            .background(Theme.canvas)
            .toolbar { Button("Done") { dismiss() } }
            .task {
                if let item, let repo = item.repository {
                    do { review = try await phone.review(host, repository: repo, number: item.number) }
                    catch { problem = error.localizedDescription }
                }
            }
        }
    }

    @ViewBuilder private func taskDetails(_ job: Work.Job) -> some View {
        if let text = job.text, !text.isEmpty { Text(text) }
        if let report = job.result {
            Text(report.summary)
            if let decided = report.decided, !decided.isEmpty { Text(decided) }
            if let verified = report.verified, !verified.isEmpty { Text(verified).foregroundStyle(Theme.muted) }
            if job.unread == true {
                Button("Mark done") { perform { try await phone.markRead(host, task: job) } }
                    .buttonStyle(.shell(.secondary)).disabled(sending)
            }
        }
        if let question = job.question {
            Text(question.text)
            ForEach(question.options ?? [], id: \.self) { option in
                Button(option) { reply = option }.buttonStyle(.shell(.secondary))
            }
        }
        if job.question != nil || job.link != nil || job.state == "working" {
            ShellField(placeholder: job.question == nil ? "Requested changes" : "Your answer", text: $reply)
            Button(job.question == nil ? "Ask for changes" : "Send answer") {
                perform { try await phone.reply(host, task: job, text: reply) }
            }.buttonStyle(.shell(.primary)).disabled(sending || reply.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        }
    }

    private func perform(_ action: @escaping () async throws -> Void) {
        sending = true
        Task {
            defer { sending = false }
            do { try await action(); dismiss() }
            catch { problem = error.localizedDescription }
        }
    }
}
