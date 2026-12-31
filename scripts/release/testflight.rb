# SPDX-License-Identifier: GPL-3.0-only
# A rerun must resume processing instead of uploading the same build twice.
require 'base64'
require 'json'
require 'net/http'
require 'openssl'
require 'tmpdir'

def encode(value)
  Base64.urlsafe_encode64(value, padding: false)
end

def token
  header = encode(JSON.generate(alg: 'ES256', kid: ENV.fetch('API_KEY_ID'), typ: 'JWT'))
  now = Time.now.to_i
  claims = encode(JSON.generate(iss: ENV.fetch('API_ISSUER'), iat: now, exp: now + 600, aud: 'appstoreconnect-v1'))
  data = "#{header}.#{claims}"
  signature = KEY.sign('SHA256', data)
  raw = OpenSSL::ASN1.decode(signature).value.map { |n| n.value.to_s(2).rjust(32, "\0") }.join
  "#{data}.#{encode(raw)}"
end

def api(path, query = {}, body = nil)
  uri = URI("https://api.appstoreconnect.apple.com/v1/#{path}")
  uri.query = URI.encode_www_form(query) unless query.empty?
  request = body ? Net::HTTP::Post.new(uri) : Net::HTTP::Get.new(uri)
  request['Authorization'] = "Bearer #{token}"
  if body
    request['Content-Type'] = 'application/json'
    request.body = JSON.generate(data: body)
  end
  response = Net::HTTP.start(uri.host, uri.port, use_ssl: true, read_timeout: 45) { |http| http.request(request) }
  abort "App Store Connect #{path}: HTTP #{response.code}" unless response.is_a?(Net::HTTPSuccess)
  JSON.parse(response.body).fetch('data') unless response.code == '204'
end

def build
  matches = api('builds', 'filter[app]' => APP, 'filter[version]' => ENV.fetch('BUILD_NUMBER'),
                'filter[preReleaseVersion.version]' => ENV.fetch('VERSION'), 'filter[preReleaseVersion.platform]' => 'IOS')
  abort 'Ambiguous build' if matches.length > 1
  matches.first
end

def included?(id)
  api("#{GROUP}/builds", 'limit' => '200').any? { |b| b['id'] == id }
end

def upload(file)
  Dir.mktmpdir do |dir|
    id = ENV.fetch('API_KEY_ID')
    File.write(File.join(dir, "AuthKey_#{id}.p8"), KEY_CONTENT, perm: 0o600)
    system({'API_PRIVATE_KEYS_DIR' => dir}, 'xcrun', 'altool', '--upload-app', '-f', file, '-t', 'ios',
           '--apiKey', id, '--apiIssuer', ENV.fetch('API_ISSUER'), exception: true)
  end
end

KEY_CONTENT = ENV.delete('API_KEY_CONTENT')
KEY = OpenSSL::PKey.read(KEY_CONTENT)
APP = ENV.fetch('ASC_APP_ID')
GROUP = "betaGroups/#{ENV.fetch('ASC_GROUP_ID')}"
abort 'Unexpected app' unless api("apps/#{APP}").dig('attributes', 'bundleId') == 'cc.metaneutrons.devknx.mobile'
group = api(GROUP)
abort 'Only internal testing is allowed' unless group.dig('attributes', 'isInternalGroup')
abort 'Unexpected beta group' unless api("#{GROUP}/app").fetch('id') == APP
upload(ARGV.fetch(0)) unless build
assigned = false
100.times do
  item = build
  if item
    state = item.dig('attributes', 'processingState')
    puts "Processing: #{state}"
    abort 'Apple rejected the build' if %w[INVALID FAILED].include?(state)
    if state == 'VALID'
      id = item.fetch('id')
      abort 'Check export compliance' unless item.dig('attributes', 'usesNonExemptEncryption') == false
      unless assigned
        unless included?(id)
          api("#{GROUP}/relationships/builds", {}, [{type: 'builds', id: id}])
        end
        assigned = true
      end
      detail = api("builds/#{id}/buildBetaDetail")
      if detail.dig('attributes', 'internalBuildState') == 'IN_BETA_TESTING' &&
         included?(id)
        puts 'Verified internal TestFlight distribution'
        exit 0
      end
    end
  end
  sleep 20
end
abort 'Timed out waiting for TestFlight'
